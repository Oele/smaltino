package net.oele.smaltino

import android.app.Application
import android.content.Context
import android.os.Bundle
import android.os.Process
import androidx.test.runner.AndroidJUnitRunner
import net.oele.smaltino.ui.MapTiles

/**
 * The usual runner, with one thing more: started with `-e smaltinoLanguage nl`, the app
 * speaks that language from its first moment, as it would for a user who chose it. The
 * app puts its texts into words once, many of them when it starts, so the choice has to
 * be there before it does. Without the argument the app is left with no choice of its
 * own, and follows the device: English, on the emulator the tests run on.
 */
class Runner : AndroidJUnitRunner() {
    private var language: String? = null
    private var proxy: String? = null

    override fun onCreate(arguments: Bundle) {
        language = arguments.getString("smaltinoLanguage")
        proxy = arguments.getString("smaltinoProxy")
        // The store screenshots (StoreShotsTest) read the time in a zone of their own, from the
        // first moment: where their world was said in the morning.
        arguments.getString("storeShotsZone")?.let { java.util.TimeZone.setDefault(java.util.TimeZone.getTimeZone(it)) }
        super.onCreate(arguments)
    }

    override fun callApplicationOnCreate(app: Application) {
        app.getSharedPreferences("smaltino", Context.MODE_PRIVATE).edit().apply {
            if (language == null) remove("language") else putString("language", language)
        }.commit()
        // Light or dark as the device has it, whatever a test before chose.
        app.getSharedPreferences("appearance", Context.MODE_PRIVATE).edit().clear().commit()
        // And effects on, as they come.
        app.getSharedPreferences("effects", Context.MODE_PRIVATE).edit().clear().commit()
        // Places in encrypted rooms without a map, as they come.
        app.getSharedPreferences("maps", Context.MODE_PRIVATE).edit().clear().commit()
        // Map tiles from the lab proxy: tests never ask OpenStreetMap, whose rules forbid
        // tiles fetched by machines. Without the proxy, from nowhere.
        MapTiles.useForTests((proxy ?: "http://127.0.0.1:9") + "/_proxy/tile/{z}/{x}/{y}.png")
        super.callApplicationOnCreate(app)
    }

    /**
     * The tests run on a thread of their own with a stack as deep as a main thread's, not on
     * the instrumentation's thread, which has one megabyte. A test calls the core itself, as a
     * peer (`runBlocking { sem.openThread(…) }`), and such a call is polled on the thread that
     * asks; the core the tests run is unoptimised, and building a timeline then takes most of
     * a megabyte, with JUnit's frames already below the test. On 9 December opening a thread
     * that way ran past the instrumentation thread's stack (SIGSEGV, "likely stack overflow"):
     * TouchTest's `aTouchJustBelowTheThreadUnderAMessageOpensIt` against the lab Synapse, in 2
     * runs of 3 by itself, and in a whole run, whose 13 tests after it then did not run.
     */
    override fun onStart() {
        val tests = Thread(null, {
            // (As the instrumentation's own thread has it.)
            runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY) }
            super.onStart()
        }, "Instr: tests", TEST_STACK)
        tests.start()
        tests.join()
    }

    private companion object {
        /** The stack of the thread the tests run on: a main thread's, as on iOS (`deep_enough`). */
        const val TEST_STACK = 8L * 1024 * 1024
    }
}
