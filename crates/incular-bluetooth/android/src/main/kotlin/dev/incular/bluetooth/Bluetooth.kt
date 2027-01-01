package dev.incular.bluetooth

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import android.os.ParcelUuid
import android.provider.Settings
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * The Android half of `incular-bluetooth`. Its Rust half asked for the permissions before, runs
 * one operation at a time on each connection, and takes the answers from any thread.
 */
@SuppressLint("MissingPermission")
@Suppress("unused")
object Bluetooth {
    /** What [nativeScanFailed] gets when the user turns Bluetooth off; Android's codes are positive. */
    private const val TURNED_OFF = -1
    /** The longest a value may be, and what comes with it. */
    private const val LARGEST_MTU = 517
    private const val SMALLEST_MTU = 23
    private val CLIENT_CONFIGURATION = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")

    private val scans = ConcurrentHashMap<Long, Scan>()
    private val connections = ConcurrentHashMap<Long, Connection>()

    /** [record] is everything the device sent, as it came from the air. */
    @JvmStatic
    private external fun nativeFound(scan: Long, address: String, rssi: Int, record: ByteArray?)

    @JvmStatic
    private external fun nativeScanFailed(scan: Long, code: Int)

    /** Each of [characteristics] is `service/characteristic/properties`; commas separate them. */
    @JvmStatic
    private external fun nativeConnected(connection: Long, mtu: Int, characteristics: String)

    /** The operation ended. [value] is what a read brought. */
    @JvmStatic
    private external fun nativeDone(connection: Long, status: Int, value: ByteArray?)

    @JvmStatic
    private external fun nativeChanged(connection: Long, characteristic: Int, value: ByteArray)

    /** The connection ended, or never came to be. */
    @JvmStatic
    private external fun nativeDisconnected(connection: Long)

    /** Null when the device has no Bluetooth, or it is off. */
    private fun adapter(context: Context): BluetoothAdapter? =
        context.getSystemService(BluetoothManager::class.java)?.adapter?.takeIf { it.isEnabled }

    /** Before Android 12 every scan counts as a way to find the user, and later unless the manifest denies it. */
    @JvmStatic
    @Suppress("DEPRECATION")
    fun scansTellLocation(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return true
        val app = context.packageManager.getPackageInfo(context.packageName, PackageManager.GET_PERMISSIONS)
        val index = app.requestedPermissions?.indexOf(Manifest.permission.BLUETOOTH_SCAN) ?: -1
        val flags = app.requestedPermissionsFlags?.getOrNull(index) ?: 0
        return flags and PackageInfo.REQUESTED_PERMISSION_NEVER_FOR_LOCATION == 0
    }

    @JvmStatic
    @Suppress("DEPRECATION")
    fun isLocationOn(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            context.getSystemService(LocationManager::class.java)?.isLocationEnabled ?: false
        } else {
            val mode = Settings.Secure.getInt(
                context.contentResolver, Settings.Secure.LOCATION_MODE, Settings.Secure.LOCATION_MODE_OFF,
            )
            mode != Settings.Secure.LOCATION_MODE_OFF
        }

    /** Before Android 12 only scans do. */
    @JvmStatic
    @Suppress("UNUSED_PARAMETER")
    fun connectionsNeedPermission(context: Context): Boolean = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

    /** Looks for devices with one of [services], separated by commas, or for all. */
    @JvmStatic
    fun startScan(context: Context, id: Long, services: String): Boolean {
        val scanner = adapter(context)?.bluetoothLeScanner ?: return false
        val filters = services.split(',').filter(String::isNotEmpty).map {
            ScanFilter.Builder().setServiceUuid(ParcelUuid.fromString(it)).build()
        }
        val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        val scan = Scan(id, context)
        scans[id] = scan
        context.registerReceiver(scan.switch, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
        scanner.startScan(filters, settings, scan)
        return true
    }

    @JvmStatic
    fun stopScan(context: Context, id: Long) {
        val scan = scans.remove(id) ?: return
        context.unregisterReceiver(scan.switch)
        adapter(context)?.bluetoothLeScanner?.stopScan(scan)
    }

    private class Scan(private val id: Long, private val context: Context) : ScanCallback() {
        val switch = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val state = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.STATE_ON)
                if (state != BluetoothAdapter.STATE_ON) fail(TURNED_OFF)
            }
        }

        override fun onScanResult(callbackType: Int, result: ScanResult) {
            nativeFound(id, result.device.address, result.rssi, result.scanRecord?.bytes)
        }

        override fun onBatchScanResults(results: List<ScanResult>) = results.forEach { onScanResult(0, it) }

        override fun onScanFailed(errorCode: Int) = fail(errorCode)

        private fun fail(code: Int) {
            if (scans.remove(id) == null) return
            context.unregisterReceiver(switch)
            nativeScanFailed(id, code)
        }
    }

    /** [nativeConnected] or [nativeDisconnected] follows, unless this returns false. */
    @JvmStatic
    fun connect(context: Context, id: Long, address: String): Boolean {
        if (!BluetoothAdapter.checkBluetoothAddress(address)) return false
        val device = adapter(context)?.getRemoteDevice(address) ?: return false
        val connection = Connection(id, context)
        context.registerReceiver(connection.switch, IntentFilter(BluetoothAdapter.ACTION_STATE_CHANGED))
        connections[id] = connection
        val gatt = device.connectGatt(context, false, connection, BluetoothDevice.TRANSPORT_LE)
        connection.gatt = gatt
        if (gatt == null) {
            connection.release()
            return false
        }
        // It failed, or the app gave up, before `gatt` was there to close.
        if (connections[id] == null) gatt.close()
        return true
    }

    /** Nothing follows. */
    @JvmStatic
    fun disconnect(id: Long) {
        val connection = connections[id] ?: return
        if (!connection.release()) return
        connection.gatt?.run {
            disconnect()
            close()
        }
    }

    /** [nativeDone] follows for these three, unless they return false. */
    @JvmStatic
    fun read(id: Long, characteristic: Int): Boolean =
        connections[id]?.let { it.gatt?.readCharacteristic(it.characteristics[characteristic]) } ?: false

    @JvmStatic
    @Suppress("DEPRECATION")
    fun write(id: Long, characteristic: Int, value: ByteArray, withResponse: Boolean): Boolean {
        val connection = connections[id] ?: return false
        val gatt = connection.gatt ?: return false
        val target = connection.characteristics[characteristic]
        val type = if (withResponse) {
            BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
        } else {
            BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return gatt.writeCharacteristic(target, value, type) == 0
        }
        target.writeType = type
        target.value = value
        return gatt.writeCharacteristic(target)
    }

    @JvmStatic
    @Suppress("DEPRECATION")
    fun notify(id: Long, characteristic: Int, enabled: Boolean): Boolean {
        val connection = connections[id] ?: return false
        val gatt = connection.gatt ?: return false
        val target = connection.characteristics[characteristic]
        if (!gatt.setCharacteristicNotification(target, enabled)) return false
        // The first call only lets values through here; this one tells the device.
        val configuration = target.getDescriptor(CLIENT_CONFIGURATION)
        if (configuration == null) {
            nativeDone(id, BluetoothGatt.GATT_SUCCESS, null)
            return true
        }
        val value = when {
            !enabled -> BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE
            target.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0 ->
                BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            else -> BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return gatt.writeDescriptor(configuration, value) == 0
        }
        configuration.value = value
        return gatt.writeDescriptor(configuration)
    }

    private class Connection(private val id: Long, private val context: Context) : BluetoothGattCallback() {
        /** Not every device reports the end of a connection when the user turns Bluetooth off. */
        val switch = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val state = intent.getIntExtra(BluetoothAdapter.EXTRA_STATE, BluetoothAdapter.STATE_ON)
                if (state != BluetoothAdapter.STATE_ON) gatt?.let { fail(it) }
            }
        }

        @Volatile
        var gatt: BluetoothGatt? = null

        /** By the numbers Rust knows them by. Set once, before Rust hears of them. */
        @Volatile
        var characteristics: List<BluetoothGattCharacteristic> = emptyList()
        private var mtu = SMALLEST_MTU
        private var discovering = false

        override fun onConnectionStateChange(gatt: BluetoothGatt, status: Int, newState: Int) {
            if (newState == BluetoothProfile.STATE_CONNECTED) {
                // Values of more than 20 bytes would be cut off otherwise.
                if (!gatt.requestMtu(LARGEST_MTU)) discover(gatt)
            } else if (newState == BluetoothProfile.STATE_DISCONNECTED) {
                fail(gatt)
            }
        }

        override fun onMtuChanged(gatt: BluetoothGatt, mtu: Int, status: Int) {
            if (status == BluetoothGatt.GATT_SUCCESS) this.mtu = mtu
            discover(gatt)
        }

        /** Once: a device may ask for another MTU later. */
        private fun discover(gatt: BluetoothGatt) {
            if (discovering) return
            discovering = true
            if (!gatt.discoverServices()) fail(gatt)
        }

        override fun onServicesDiscovered(gatt: BluetoothGatt, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS) return fail(gatt)
            characteristics = gatt.services.flatMap { it.characteristics }
            nativeConnected(id, mtu, characteristics.joinToString(",") { "${it.service.uuid}/${it.uuid}/${it.properties}" })
        }

        private fun fail(gatt: BluetoothGatt) {
            // Android allows few open ones, whether connected or not.
            gatt.close()
            if (release()) nativeDisconnected(id)
        }

        /** False when that had happened before. */
        fun release(): Boolean {
            if (connections.remove(id) == null) return false
            context.unregisterReceiver(switch)
            return true
        }

        override fun onCharacteristicRead(
            gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray, status: Int,
        ) = nativeDone(id, status, value)

        override fun onCharacteristicWrite(
            gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int,
        ) = nativeDone(id, status, null)

        override fun onDescriptorWrite(gatt: BluetoothGatt, descriptor: BluetoothGattDescriptor, status: Int) =
            nativeDone(id, status, null)

        override fun onCharacteristicChanged(
            gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, value: ByteArray,
        ) {
            // The list holds these very objects.
            val index = characteristics.indexOfFirst { it === characteristic }
            if (index >= 0) nativeChanged(id, index, value)
        }

        // Before Android 13 the value comes inside the characteristic. Later versions don't call these.

        @Deprecated("Deprecated in Java")
        @Suppress("DEPRECATION")
        override fun onCharacteristicRead(
            gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic, status: Int,
        ) = onCharacteristicRead(gatt, characteristic, characteristic.value ?: ByteArray(0), status)

        @Deprecated("Deprecated in Java")
        @Suppress("DEPRECATION")
        override fun onCharacteristicChanged(gatt: BluetoothGatt, characteristic: BluetoothGattCharacteristic) =
            onCharacteristicChanged(gatt, characteristic, characteristic.value ?: ByteArray(0))
    }
}
