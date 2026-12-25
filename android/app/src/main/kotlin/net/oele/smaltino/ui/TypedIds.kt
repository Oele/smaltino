package net.oele.smaltino.ui

import java.net.URI

private const val LABEL = "[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"

/**
 * A person's or a room's address written out, "@ada:example.org" or "#kiln:example.org", with
 * nothing against it but what words are put between. Web addresses and code between backticks
 * are taken whole first, so that nothing in them is one. (A server's labels are counted, no
 * more than an ID has room for, and not tried again in another way, `+`: Android's search has a
 * limit to what it can go back over, and a message can have tens of thousands of them.)
 */
private val TYPED = Regex(
    """(?i:${ADDRESS.pattern})|(?s:```.*?(?:```|\z)|``.*?``)|`[^`\n]*`""" +
        """|(?<![^\s\p{Z}(\[{<"'“‘«,;$TABLE_MARKS])([@#][A-Za-z0-9._=+/-]+:""" +
        """($LABEL(?:\.$LABEL){0,126}+|\[[0-9A-Fa-f:.]+])(?::([0-9]{1,5}))?)""" +
        """(?=[.:]*(?:$|[\s\p{Z})\]}>"'”’»,;!?…$TABLE_MARKS]))""",
)

/**
 * Where the addresses of people and rooms stand that are written out in [text]. As on the web
 * (MessageText.tsx) and on iOS (Links.swift).
 */
internal fun typedIds(text: String): List<IntRange> {
    if (':' !in text || '@' !in text && '#' !in text) return emptyList()
    return TYPED.findAll(text).mapNotNull { found ->
        val id = found.groups[1] ?: return@mapNotNull null
        val host = found.groups[2]?.value ?: return@mapNotNull null
        id.range.takeIf { id.value.length <= 255 && isServer(host, found.groups[3]?.value?.toInt()) }
    }.toList()
}

/**
 * Whether what stands after the colon is a server's name, told without asking anyone: one with
 * a dot or a port, or an address literal. Not the "30" of "#12:30" or the "print" of "@media:print".
 */
private fun isServer(host: String, port: Int?): Boolean = when {
    port != null && port > 65535 -> false
    host.startsWith('[') -> runCatching { URI("https://$host").host }.getOrNull() != null
    host.all { it.isDigit() || it == '.' } -> host.split('.').let { all -> all.size == 4 && all.all { it.toIntOrNull() in 0..255 } }
    '.' in host -> host.substringAfterLast('.').any(Char::isLetter)
    else -> port != null || host.equals("localhost", ignoreCase = true)
}
