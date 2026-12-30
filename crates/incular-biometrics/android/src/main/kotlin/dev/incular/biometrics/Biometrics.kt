package dev.incular.biometrics

import android.Manifest
import android.annotation.TargetApi
import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.hardware.fingerprint.FingerprintManager
import android.os.Build
import android.os.CancellationSignal

/** The Android half of `incular-biometrics`; its Rust half calls this on the main thread. */
@Suppress("unused")
object Biometrics {
    // What [route] answers, as in `android.rs`.
    private const val PROMPT = 0
    private const val LOCK_SCREEN = 1
    private const val NOT_ENROLLED = 2
    private const val UNSUPPORTED = 3

    /** The prompts on screen. */
    private val open = HashMap<Long, CancellationSignal>()

    /** The user was recognized. The only call that lets them pass. */
    @JvmStatic
    private external fun nativeVerified(id: Long)

    /** [code] is a `BiometricPrompt.BIOMETRIC_ERROR_*`. */
    @JvmStatic
    private external fun nativeFailed(id: Long, code: Int, message: String)

    /** Whether the manifest has the permission, which Android 9 introduced. */
    @JvmStatic
    fun isDeclared(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.P ||
            context.checkSelfPermission(Manifest.permission.USE_BIOMETRIC) == PackageManager.PERMISSION_GRANTED

    /** Whether the prompt could ask for a finger or face now. */
    @JvmStatic
    @Suppress("DEPRECATION")
    fun isEnrolled(context: Context): Boolean = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R ->
            context.getSystemService(BiometricManager::class.java)
                .canAuthenticate(Authenticators.BIOMETRIC_WEAK) == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q ->
            context.getSystemService(BiometricManager::class.java)
                .canAuthenticate() == BiometricManager.BIOMETRIC_SUCCESS
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.P ->
            // Null without a sensor.
            context.getSystemService(FingerprintManager::class.java)?.hasEnrolledFingerprints() == true
        else -> false
    }

    /** Whether the user has set a PIN, pattern or password. */
    @JvmStatic
    fun hasScreenLock(context: Context): Boolean =
        context.getSystemService(KeyguardManager::class.java).isDeviceSecure

    /** How this version of Android can ask. */
    @JvmStatic
    fun route(context: Context, biometricsOnly: Boolean): Int = when {
        // Reports by itself what is missing.
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> PROMPT
        biometricsOnly -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) PROMPT else UNSUPPORTED
        hasScreenLock(context) -> LOCK_SCREEN
        else -> NOT_ENROLLED
    }

    /** The system's page that asks for the screen lock. */
    @JvmStatic
    @Suppress("DEPRECATION")
    fun lockScreen(context: Context, reason: String): Intent? =
        context.getSystemService(KeyguardManager::class.java).createConfirmDeviceCredentialIntent(appName(context), reason)

    /** Shows the prompt, which answers [nativeVerified] or [nativeFailed] once. */
    @JvmStatic
    @TargetApi(Build.VERSION_CODES.P)
    fun open(activity: Activity, id: Long, reason: String, biometricsOnly: Boolean) {
        val executor = activity.mainExecutor
        val builder = BiometricPrompt.Builder(activity)
            .setTitle(appName(activity))
            .setDescription(reason)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            builder.setAllowedAuthenticators(
                if (biometricsOnly) {
                    Authenticators.BIOMETRIC_WEAK
                } else {
                    Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL
                },
            )
        }
        // Android wants this button exactly when there is no screen lock to fall back to.
        if (biometricsOnly) {
            builder.setNegativeButton(activity.getString(android.R.string.cancel), executor) { _, _ ->
                fail(id, BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, "")
            }
        }
        val prompt = builder.build()
        val signal = CancellationSignal()
        open[id] = signal
        prompt.authenticate(
            signal,
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) {
                    if (open.remove(id) != null) nativeVerified(id)
                }

                // After a wrong finger, onAuthenticationFailed, the prompt stays open.
                override fun onAuthenticationError(code: Int, message: CharSequence?) =
                    fail(id, code, message?.toString() ?: "")
            },
        )
    }

    /** Closes the prompt, if it is still open. */
    @JvmStatic
    fun cancel(id: Long) {
        open[id]?.cancel()
    }

    private fun fail(id: Long, code: Int, message: String) {
        if (open.remove(id) != null) nativeFailed(id, code, message)
    }

    private fun appName(context: Context): CharSequence =
        context.applicationInfo.loadLabel(context.packageManager)
}
