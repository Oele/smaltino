package net.oele.smaltino

import java.io.Closeable
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

internal fun sha(bytes: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

/** What `version.json` says of a version, as scripts/changes.py writes it. */
internal fun versionJson(offer: Updater.Offer, file: String, changes: String? = null): ByteArray {
    val more = changes?.let { ", \"changes\": $it" }.orEmpty()
    return "{\"code\": ${offer.code}, \"name\": \"${offer.name}\", \"file\": \"$file\", \"sha256\": \"${offer.sha256}\"$more}".toByteArray()
}

/** A question asked of a [WebHere]. */
internal class Question(val method: String, val path: String, val headers: Map<String, String>)

/**
 * An answer of a [WebHere]. [slow]: its body comes in pieces, over a second or two.
 * [cut]: the connection ends half way it.
 */
internal class Answered(
    val status: Int,
    val body: ByteArray = ByteArray(0),
    val headers: Map<String, String> = emptyMap(),
    val slow: Boolean = false,
    val cut: Boolean = false,
)

/** A small web server on the device, called [host], that keeps what it was [asked]. */
internal open class WebHere(private val host: String = "127.0.0.1", private val answer: (Question) -> Answered) : Closeable {
    private val server = ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))
    val address = "http://$host:${server.localPort}"
    val asked = CopyOnWriteArrayList<Question>()

    init {
        thread(isDaemon = true) {
            while (true) {
                val client = try {
                    server.accept()
                } catch (e: SocketException) {
                    break
                }
                thread(isDaemon = true) { client.use { runCatching { serve(it) } } }
            }
        }
    }

    fun holds(url: URL) = url.host == host && url.port == server.localPort

    private fun serve(socket: Socket) {
        val request = socket.getInputStream().bufferedReader()
        val (method, path) = request.readLine()?.split(" ")?.takeIf { it.size == 3 } ?: return
        val headers = generateSequence { request.readLine()?.takeIf { it.isNotEmpty() } }
            .associate { it.substringBefore(':').lowercase() to it.substringAfter(':').trim() }
        val question = Question(method, path, headers)
        asked += question
        val said = answer(question)
        val out = socket.getOutputStream()
        val more = said.headers.entries.joinToString("") { "${it.key}: ${it.value}\r\n" }
        out.write("HTTP/1.1 ${said.status} Said\r\nContent-Length: ${said.body.size}\r\n${more}Connection: close\r\n\r\n".toByteArray())
        if (method == "HEAD" || said.status == 304) return
        if (said.cut) {
            out.write(said.body, 0, said.body.size / 2)
            return
        }
        if (!said.slow) {
            out.write(said.body)
            return
        }
        for (at in said.body.indices step PIECE) {
            out.write(said.body, at, minOf(PIECE, said.body.size - at))
            out.flush()
            Thread.sleep(50)
        }
    }

    override fun close() = server.close()

    private companion object {
        const val PIECE = 32 * 1024
    }
}

/**
 * The project's own site as `scripts/publish-android.sh` leaves one: `version.json`, with what
 * changed ([changes], a JSON list as scripts/changes.py writes it) where given, and the file it
 * names, whose fetches are counted. [slow]: the file comes in pieces, over a second or two.
 * [tagged]: version.json comes with an ETag, as the project's site sends it, and asked for
 * with the same one again, the site answers that it is unchanged (304), which is counted.
 */
internal class SiteHere(
    @Volatile var code: Int,
    @Volatile var apk: ByteArray,
    private val slow: Boolean = false,
    private val tagged: Boolean = false,
) : Closeable {
    private val web = WebHere { answer(it) }
    val address = web.address
    val asked get() = web.asked
    val fetched = AtomicInteger()
    val unchanged = AtomicInteger()

    @Volatile var changes: String? = null
    val offer get() = Updater.Offer(code, "9.9.$code", sha(apk))

    private fun answer(question: Question): Answered {
        val said = offer
        val file = "smaltino-${said.code}.apk"
        if (question.path == "/$file") return Answered(200, apk, slow = slow).also { fetched.incrementAndGet() }
        if (question.path != "/version.json") return Answered(404)
        val body = versionJson(said, file, changes)
        if (!tagged) return Answered(200, body)
        val tag = mapOf("ETag" to "\"${sha(body).take(16)}\"")
        if (question.headers["if-none-match"] != tag.getValue("ETag")) return Answered(200, body, tag)
        unchanged.incrementAndGet()
        return Answered(304, headers = tag)
    }

    override fun close() = web.close()
}

/**
 * GitHub, as far as an app that looks for a newer version sees it, answering as it did in
 * December 2026: the releases of one repository, each under its tag, with the files it holds.
 * A file of the latest release is asked for without its tag, and the answer is where it is
 * under its tag; that is answered with where the file itself is, on another host ([files]).
 */
internal class GitHubHere : Closeable {
    /** A release's files, by name. */
    class Release(val files: MutableMap<String, ByteArray>)

    val releases = java.util.concurrent.ConcurrentHashMap<String, Release>()

    /** The tag of the release that is the latest: none, and there are no releases to speak of. */
    @Volatile var latest: String? = null

    /** What it answers whatever it is asked, instead of what it has. */
    @Volatile var instead: Answered? = null

    /** The host where files are, in the place of [files]: one that is not GitHub's. */
    @Volatile var elsewhere: String? = null

    /** The APKs break off half way. */
    @Volatile var cut = false

    /** Where the files are: "localhost", which is not the "127.0.0.1" of the site itself. */
    val files = WebHere("localhost") { question ->
        val (tag, name) = question.path.substringBefore('?').removePrefix("/kept/").split('/')
        releases[tag]?.files?.get(name)?.let { Answered(200, it, cut = cut && name.endsWith(".apk")) } ?: Answered(404)
    }

    val site = WebHere { question -> instead ?: answer(question.path) }

    val address = "${site.address}/Oele/smaltino/releases"

    fun source() = GitHubReleases(address) { site.holds(it) || files.holds(it) }

    /** Everything it was asked: "GET /latest/download/version.json", a file's host as "files:". */
    val asked: List<String>
        get() = site.asked.map { "${it.method} ${it.path.removePrefix("/Oele/smaltino/releases")}" } +
            files.asked.map { "${it.method} files:${it.path.substringBefore('?')}" }

    private fun answer(path: String): Answered {
        val under = path.removePrefix("/Oele/smaltino/releases/")
        val tag = latest
        if (under.startsWith("latest/download/")) {
            if (tag == null) return Answered(404, "Not Found".toByteArray(), COOKIES)
            return Answered(302, headers = COOKIES + ("Location" to "$address/download/$tag/${under.removePrefix("latest/download/")}"))
        }
        val (of, name) = under.removePrefix("download/").split('/')
        if (releases[of]?.files?.containsKey(name) != true) return Answered(404, "Not Found".toByteArray())
        return Answered(302, headers = mapOf("Location" to "${elsewhere ?: files.address}/kept/$of/$name?sig=not-for-the-log"))
    }

    /** Makes a release of [code] and lets it be the latest: whole, unless [files] says otherwise. */
    fun release(
        code: Int,
        apk: ByteArray,
        changes: String? = null,
        files: MutableMap<String, ByteArray>.() -> Unit = {},
    ): Updater.Offer {
        val offer = Updater.Offer(code, "9.9.$code", sha(apk))
        releases["android-$code"] = Release(
            mutableMapOf(
                "smaltino.apk" to apk,
                "smaltino.apk.sha256" to "${sha(apk)}  smaltino.apk\n".toByteArray(),
                "version.json" to versionJson(offer, "smaltino.apk", changes),
            ).apply(files),
        )
        latest = "android-$code"
        return offer
    }

    override fun close() {
        site.close()
        files.close()
    }

    private companion object {
        val COOKIES = mapOf("Set-Cookie" to "_octo=GH1.1.1; domain=.github.com; path=/")
    }
}
