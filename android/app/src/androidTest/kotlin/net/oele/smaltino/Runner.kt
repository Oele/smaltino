package net.oele.smaltino

import android.app.Application
import android.content.Context
import android.os.Bundle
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
}
