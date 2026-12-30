package dev.incular

import android.app.Service
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.os.BatteryManager
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.util.Log
import org.json.JSONArray

/**
 * Has Android start the app for the tasks that Rust keeps the schedules of
 * (`incular_platform::background`), one job for each. On any thread.
 */
internal object BackgroundTasks {
    /** Away from the job numbers that an app or WorkManager is likely to use. */
    private const val FIRST_JOB = 0x496E6300
    private const val NAME = "name"
    private const val DUE = "due"
    private const val NETWORK = "network"
    private const val CHARGING = "charging"

    /** A job that Android runs now. */
    private class Run(val service: BackgroundTaskService, val job: JobParameters)

    private val main = Handler(Looper.getMainLooper())
    private val running = HashMap<String, Run>()

    /** The tasks to have jobs for; null before Rust has said so in this process. */
    private var wanted: List<PersistableBundle>? = null

    @JvmStatic
    fun isDeclared(context: Context): Boolean = hasService(context, BackgroundTaskService::class.java)

    /** [json] lists all tasks. */
    @JvmStatic
    @Synchronized
    fun arrange(context: Context, json: String) {
        val tasks = JSONArray(json)
        wanted = (0 until tasks.length()).map { index ->
            val task = tasks.getJSONObject(index)
            PersistableBundle().apply {
                putString(NAME, task.getString(NAME))
                putLong(DUE, task.getLong(DUE))
                putBoolean(NETWORK, task.getBoolean(NETWORK))
                putBoolean(CHARGING, task.getBoolean(CHARGING))
            }
        }
        fitJobs(context)
    }

    /** The task [name] has ended, and [arrange] knows its next time. */
    @JvmStatic
    @Synchronized
    fun finished(context: Context, name: String) {
        running.remove(name)?.let { it.service.jobFinished(it.job, false) }
        // A new job with the number of one that runs stops it. Android hears of the end through
        // the main looper too, so this comes after.
        main.post {
            try {
                fitJobs(context)
            } catch (error: RuntimeException) {
                Log.w("Incular", "cannot schedule the background tasks", error)
            }
        }
    }

    @JvmStatic
    fun isCharging(context: Context): Boolean = context.getSystemService(BatteryManager::class.java).isCharging

    fun name(job: JobParameters): String? = job.extras.getString(NAME)

    @Synchronized
    fun started(name: String, service: BackgroundTaskService, job: JobParameters) {
        running[name] = Run(service, job)
    }

    /** Android takes [job] back. False if its task has ended already. */
    @Synchronized
    fun stopped(name: String, job: JobParameters): Boolean {
        if (running[name]?.job?.jobId != job.jobId) return false
        running.remove(name)
        return true
    }

    /** Makes the jobs fit [wanted], except those that run: [finished] comes back for them. */
    @Synchronized
    private fun fitJobs(context: Context) {
        val wanted = wanted ?: return
        val scheduler = context.getSystemService(JobScheduler::class.java)
        val service = ComponentName(context, BackgroundTaskService::class.java)
        val all = scheduler.allPendingJobs
        // Taken by any job of the app, or by one of these that runs.
        val taken = (all.map { it.id } + running.values.map { it.job.jobId }).toMutableSet()
        val pending = all.filter { it.service == service && it.extras.getString(NAME) !in running }
            .associateBy { it.extras.getString(NAME) }
        val names = wanted.map { it.getString(NAME) }.toSet()
        for ((name, job) in pending) if (name !in names) scheduler.cancel(job.id)
        for (task in wanted) {
            val name = task.getString(NAME)
            if (name in running) continue
            val known = pending[name]
            if (known != null && isSame(known.extras, task)) continue
            val id = known?.id ?: generateSequence(FIRST_JOB) { it + 1 }.first { it !in taken }
            taken += id
            val wait = task.getLong(DUE) - System.currentTimeMillis()
            val job = JobInfo.Builder(id, service)
                .setExtras(task)
                // Also after the device restarts.
                .setPersisted(true)
                .setMinimumLatency(wait.coerceAtLeast(0))
                .setRequiresCharging(task.getBoolean(CHARGING))
                .setRequiredNetworkType(
                    if (task.getBoolean(NETWORK)) JobInfo.NETWORK_TYPE_ANY else JobInfo.NETWORK_TYPE_NONE,
                )
                .build()
            check(scheduler.schedule(job) == JobScheduler.RESULT_SUCCESS) { "Android refused the task $name" }
        }
    }

    private fun isSame(one: PersistableBundle, other: PersistableBundle): Boolean =
        one.getLong(DUE) == other.getLong(DUE) &&
            one.getBoolean(NETWORK) == other.getBoolean(NETWORK) &&
            one.getBoolean(CHARGING) == other.getBoolean(CHARGING)

    fun hasService(context: Context, service: Class<out Service>): Boolean = try {
        context.packageManager.getServiceInfo(ComponentName(context, service), 0)
        true
    } catch (_: PackageManager.NameNotFoundException) {
        false
    }
}

/** Runs one task for each job, in a process that Android may have started only for it. */
internal class BackgroundTaskService : JobService() {
    override fun onStartJob(job: JobParameters): Boolean {
        val name = BackgroundTasks.name(job) ?: return false
        // Before Rust starts: it arranges all tasks then, which must not touch this one.
        BackgroundTasks.started(name, this, job)
        if (!IncularNative.startWithoutActivity(applicationContext)) {
            BackgroundTasks.stopped(name, job)
            return false
        }
        IncularNative.nativeRunTask(name)
        return true
    }

    override fun onStopJob(job: JobParameters): Boolean {
        val name = BackgroundTasks.name(job) ?: return false
        if (!BackgroundTasks.stopped(name, job)) return false
        IncularNative.nativeStopTask(name)
        // Rust replaces this job, unless the process ends first.
        return true
    }
}
