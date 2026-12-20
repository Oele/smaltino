package net.oele.smaltino

import android.app.Application
import android.content.Context
import java.io.File

/** Lives as long as the app's process: the signed-in account outlasts the screens that show it. */
class SmaltinoApplication : Application() {
    lateinit var account: Account
        private set
    lateinit var notifier: Notifier
        private set

    override fun onCreate() {
        super.onCreate()
        Language.start(this)
        net.oele.smaltino.ui.Fonts.load(this)
        net.oele.smaltino.ui.Appearance.load(this)
        net.oele.smaltino.ui.TextSize.load(this)
        net.oele.smaltino.ui.Effects.load(this)
        net.oele.smaltino.ui.Developer.load(this)
        net.oele.smaltino.ui.Sending.load(this)
        AppLock.load(this)
        Push.start(this)
        // (Also gives the core the app's name for itself in every request: Platform.userAgent.)
        Platform.init(this, logFilter())
        notifier = Notifier(this, getSharedPreferences("smaltino", MODE_PRIVATE))
        registerActivityLifecycleCallbacks(notifier)
        account = Account(this, notifier)
        Resting.start(this)
        UnifiedPushing.start(this)
        Built.updates?.start(this)
        forgetLeftBehind(this)
    }

    /**
     * What the core is to log beyond warnings, for finding a fault: the one line of the
     * file `log-filter` among the app's own files, if someone put it there.
     *
     *     adb shell "run-as net.oele.smaltino sh -c 'echo debug > files/log-filter'"
     *     adb logcat -s smaltino
     */
    private fun logFilter(): String =
        File(filesDir, "log-filter").takeIf(File::isFile)?.readText()?.trim().orEmpty()

    companion object {
        /**
         * Deletes what an earlier version kept on the device that nothing reads any more: the
         * rooms once chosen for the reading view (its file of preferences), which is gone.
         */
        fun forgetLeftBehind(context: Context) {
            context.deleteSharedPreferences("reading")
        }
    }
}
