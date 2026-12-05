package net.oele.smaltino

import java.net.Socket
import java.net.URL
import java.net.URLEncoder

/**
 * The user approves the new device's sign-in at `url`, as a browser would: the server's
 * sign-in page first, then allowing it. Gives the page where it was allowed. Over a plain socket (Android's HTTP refuses the
 * lab, which has no TLS), keeping cookies and following local redirects. When a callback is expected, return it without opening it.
 */
internal fun approveInBrowser(url: String, name: String, password: String, callback: BrowserCallback? = null): String {
    val cookies = mutableMapOf<String, String>()
    var (at, page) = fetch(url, null, cookies)
    if (page.contains("name=\"password\"")) {
        val (action, fields) = form(page, at, null)
        val answer = fetch(action, fields + listOf("username" to name, "password" to password), cookies)
        at = answer.first
        page = answer.second
    }
    val (action, fields) = form(page, at, "action" to "allow")
    val (end, _) = fetch(action, fields, cookies, callback)
    return if (callback == null) page else end
}

/** GETs `url`, or POSTs `form`; follows redirects; gives where it ended and what it said. */
private fun fetch(url: String, form: List<Pair<String, String>>?, cookies: MutableMap<String, String>, callback: BrowserCallback? = null): Pair<String, String> {
    var at = URL(url)
    var post = form
    repeat(8) {
        val body = post?.joinToString("&") { (k, v) -> URLEncoder.encode(k, "UTF-8") + "=" + URLEncoder.encode(v, "UTF-8") }?.toByteArray()
        val answer = Socket(at.host, at.port).use { socket ->
            val head = "${if (body != null) "POST" else "GET"} ${at.file} HTTP/1.0\r\n" +
                "Host: ${at.host}:${at.port}\r\n" +
                (if (cookies.isNotEmpty()) "Cookie: ${cookies.entries.joinToString("; ") { "${it.key}=${it.value}" }}\r\n" else "") +
                (if (body != null) "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: ${body.size}\r\n" else "") +
                "\r\n"
            socket.getOutputStream().apply {
                write(head.toByteArray())
                if (body != null) write(body)
                flush()
            }
            socket.getInputStream().readBytes().decodeToString()
        }
        val headers = answer.substringBefore("\r\n\r\n").split("\r\n")
        for (line in headers.filter { it.startsWith("set-cookie:", ignoreCase = true) }) {
            val pair = line.substringAfter(":").trim().substringBefore(";")
            cookies[pair.substringBefore("=")] = pair.substringAfter("=")
        }
        val status = headers.first().split(" ")[1].toInt()
        val location = headers.firstOrNull { it.startsWith("location:", ignoreCase = true) }?.substringAfter(":")?.trim()
        if (status in 300..399 && location != null) {
            if (callback?.matches(location) == true) return location to ""
            val next = URL(at, location)
            check(next.protocol == at.protocol && next.authority == at.authority) { "Unexpected redirect outside the lab" }
            at = next
            post = null
        } else {
            check(status in 200..299) { "$at: ${headers.first()}" }
            return at.toString() to answer.substringAfter("\r\n\r\n")
        }
    }
    error("too many redirects from $url")
}

/** The first form on `page` (or the one that sends `want`): where it goes, and its fields. */
private fun form(page: String, base: String, want: Pair<String, String>?): Pair<String, List<Pair<String, String>>> {
    fun attribute(tag: String, name: String): String? =
        Regex("$name=\"([^\"]*)\"").find(tag)?.groupValues?.get(1)?.replace("&amp;", "&")
    for (form in page.split("<form").drop(1)) {
        val inside = form.substringBefore("</form>")
        val head = inside.substringBefore(">")
        val fields = mutableListOf<Pair<String, String>>()
        var hasWant = want == null
        for (tag in inside.split("<").filter { it.startsWith("input") || it.startsWith("button") }) {
            val name = attribute(tag, "name") ?: continue
            val value = attribute(tag, "value").orEmpty()
            val wanted = want == (name to value)
            hasWant = hasWant || wanted
            if (wanted || tag.contains("type=\"hidden\"")) fields += name to value
        }
        if (hasWant) return URL(URL(base), attribute(head, "action").orEmpty()).toString() to fields
    }
    error("no such form on the page: $page")
}
