package net.oele.smaltino

import android.net.Network
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.MalformedURLException
import java.net.URL
import org.json.JSONException
import org.json.JSONObject

/** What a `version.json` says (scripts/changes.py writes it): a version, its file's name, what changed. */
internal class Published(val offer: Updater.Offer, val file: String, val changes: List<WhatsNew.Change>, val body: String) {
    companion object {
        /** Read out of [body], or an [IOException] where that is no version.json. */
        fun read(body: String): Published {
            val said = try {
                val json = JSONObject(body)
                Published(
                    Updater.Offer(json.getInt("code"), json.getString("name"), json.getString("sha256").lowercase()),
                    json.getString("file"),
                    WhatsNew.read(json),
                    body,
                )
            } catch (_: JSONException) {
                throw Refused("no version.json")
            }
            // A file's name and nothing else: what is published does not get to send the app elsewhere.
            if (!Regex("[A-Za-z0-9._-]+\\.apk").matches(said.file)) throw Refused("an odd file name")
            if (!Regex("[0-9a-f]{64}").matches(said.offer.sha256)) throw Refused("no SHA-256")
            if (said.offer.code <= 0) throw Refused("no version")
            return said
        }
    }
}

/**
 * A place answered, but not with what was asked of it. Said without its address: one of them
 * is not to be known, and GitHub's for a file hold a signature.
 */
internal open class Refused(what: String) : IOException(what)

/** A place wants to be left alone until [until] (the clock's milliseconds). */
internal class LeftAlone(val until: Long) : Refused("asked too often")

/** A place where newer versions of the app are published: their `version.json` and their APKs. */
internal interface UpdateSource {
    /** What it is called in the log, and where what it said is kept. */
    val name: String

    /**
     * The newest version there, or null where that is known to be no newer than [installed].
     * [known] is what this place said last: given again where nothing has changed since.
     */
    fun newest(installed: Int, known: Published?): Published?

    /** The address of the APK of [offer] there. */
    fun apk(offer: Updater.Offer): String

    /** Opens one of its addresses, over [via] if given. Not to be trusted to have answered 200. */
    fun open(address: String, via: Network? = null): HttpURLConnection
}

/**
 * The releases of a repository on GitHub, as `scripts/publish-android-github.py` makes them: one for
 * each version, tagged `android-` and its number, which holds `smaltino.apk` and `version.json`;
 * the newest is the repository's "latest". Only Android's releases may be "latest" there.
 *
 * Asked for the latest release's version.json, GitHub answers with where it is, and that names
 * the tag. So where there is nothing new, which is nearly always, that one answer, which has no
 * body, is all that is asked. This goes by the releases' plain addresses, not by GitHub's API,
 * which allows 60 questions an hour from one IP address, everyone behind it together.
 *
 * GitHub sends whoever fetches a file on to a host of its own that keeps them. The app goes
 * along only to GitHub's own hosts and only over TLS ([trusted]; the tests say otherwise).
 */
internal class GitHubReleases(address: String, private val trusted: (URL) -> Boolean = Companion::atGitHub) : UpdateSource {
    override val name = "GitHub"
    private val releases = address.trimEnd('/')

    override fun newest(installed: Int, known: Published?): Published? {
        val first = ask(URL("$releases/latest/download/version.json"), "GET", null)
        val next = try {
            redirect(first)
        } catch (e: IOException) {
            first.disconnect()
            throw e
        }
        val tagged = next?.let { Regex("/download/android-([1-9][0-9]*)/").find(it.path) }?.groupValues?.get(1)?.toIntOrNull()
        if (next != null) first.disconnect()
        if (tagged != null) {
            if (tagged <= installed) return null
            if (tagged == known?.offer?.code) return known
        }
        val said = Published.read(textOf(if (next == null) first else open(next.toString())))
        if (tagged != null && said.offer.code != tagged) throw Refused("a release of another version than its tag")
        if (said.offer.code <= installed) return null
        // Not offered before its APK is there: a release can be made by hand, a file at a time.
        val file = ask(URL(apk(said.offer)), "HEAD", null)
        try {
            if (file.responseCode != 200 && redirect(file) == null) throw refused(file)
        } finally {
            file.disconnect()
        }
        return said
    }

    override fun apk(offer: Updater.Offer) = "$releases/download/android-${offer.code}/smaltino.apk"

    override fun open(address: String, via: Network?): HttpURLConnection {
        var at = URL(address)
        repeat(REDIRECTS + 1) {
            val connection = ask(at, "GET", via)
            try {
                at = redirect(connection) ?: return connection
            } catch (e: IOException) {
                connection.disconnect()
                throw e
            }
            connection.disconnect()
        }
        throw Refused("sent on too often")
    }

    /** One question, sent nowhere else by itself: where it is sent on to is looked at first ([redirect]). */
    private fun ask(at: URL, method: String, via: Network?): HttpURLConnection {
        if (!trusted(at)) throw Refused("not an address of GitHub's")
        return connect(at, via).apply {
            instanceFollowRedirects = false
            requestMethod = method
        }
    }

    /** Where the answer of [connection] sends the app on to; null where it does not. */
    private fun redirect(connection: HttpURLConnection): URL? {
        if (connection.responseCode !in listOf(301, 302, 303, 307, 308)) return null
        val to = try {
            URL(connection.url, connection.getHeaderField("Location") ?: throw Refused("sent on to nowhere"))
        } catch (_: MalformedURLException) {
            throw Refused("sent on to nowhere")
        }
        if (!trusted(to)) throw Refused("sent on to a host that is not GitHub's")
        return to
    }

    companion object {
        private const val REDIRECTS = 5

        /** Whether [url] is the address of GitHub's site, or of a host it keeps files on, over TLS. */
        fun atGitHub(url: URL): Boolean =
            url.protocol == "https" && (url.port == -1 || url.port == 443) && url.userInfo == null &&
                url.host.lowercase().let { it == "github.com" || it.endsWith(".githubusercontent.com") }
    }
}

/**
 * The project's own site, as `scripts/publish-android.sh` leaves it: a folder with `version.json`
 * and the APK that names, and no older ones. Asked again, it answers "as before" (304) where the
 * file has not changed since.
 */
internal class OwnSite(address: String) : UpdateSource {
    override val name = "the site"
    private val folder = address.trimEnd('/')

    /** Its version.json as it was last sent, with what tells whether it changed since. */
    private class Heard(val tag: String?, val modified: String?, val said: Published)

    @Volatile private var heard: Heard? = null

    override fun newest(installed: Int, known: Published?): Published = versionJson()

    override fun apk(offer: Updater.Offer): String {
        val said = heard?.said?.takeIf { it.offer == offer } ?: versionJson()
        if (said.offer != offer) throw Refused("another version")
        return "$folder/${said.file}"
    }

    override fun open(address: String, via: Network?): HttpURLConnection = connect(URL(address), via)

    private fun versionJson(): Published {
        val connection = open("$folder/version.json")
        val before = heard
        before?.tag?.let { connection.setRequestProperty("If-None-Match", it) }
        before?.modified?.let { connection.setRequestProperty("If-Modified-Since", it) }
        try {
            if (before != null && connection.responseCode == HttpURLConnection.HTTP_NOT_MODIFIED) return before.said
            val said = Published.read(textOf(connection))
            heard = Heard(connection.getHeaderField("ETag"), connection.getHeaderField("Last-Modified"), said)
            return said
        } finally {
            connection.disconnect()
        }
    }
}

/** A connection to [at], over [via] if given, that names the app as all its requests do. */
private fun connect(at: URL, via: Network?): HttpURLConnection =
    ((via?.openConnection(at) ?: at.openConnection()) as HttpURLConnection).apply {
        setRequestProperty("User-Agent", Platform.userAgent)
        connectTimeout = 20_000
        readTimeout = 60_000
        useCaches = false
    }

/** The body of an answer that is a version.json, some kilobytes. */
private fun textOf(connection: HttpURLConnection): String = try {
    if (connection.responseCode != 200) throw refused(connection)
    connection.inputStream.use { input ->
        val body = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            body.write(buffer, 0, read)
            if (body.size() > VERSION_JSON_AT_MOST) throw Refused("no version.json: too large")
        }
        body.toByteArray().decodeToString()
    }
} finally {
    connection.disconnect()
}

private const val VERSION_JSON_AT_MOST = 512 * 1024

/**
 * What to make of an answer that is not what was asked for. With a time to wait ("too many
 * requests", 429, or 403 as GitHub also says it; "not now", 503), the place is left alone until
 * then, a day at most; "too many requests" without one: an hour.
 */
internal fun refused(connection: HttpURLConnection, now: Long = Updater.clock()): Refused {
    val status = connection.responseCode
    val said = connection.getHeaderField("Retry-After")?.trim()
    // In seconds, or as a date.
    val wait = said?.toLongOrNull()?.coerceIn(0, DAY / 1000)?.times(1000)
        ?: connection.getHeaderFieldDate("Retry-After", 0).takeIf { it > 0 }?.minus(now)?.coerceIn(0, DAY)
        ?: HOUR.takeIf { status == 429 }
    return if (wait != null && status in listOf(403, 429, 503)) LeftAlone(now + wait) else Refused("answered $status")
}

private const val HOUR = 60 * 60 * 1000L
private const val DAY = 24 * HOUR
