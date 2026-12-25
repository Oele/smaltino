package net.oele.smaltino

import net.oele.smaltino.ui.typedIds
import org.junit.Assert.assertEquals
import org.junit.Test

/** The addresses of people and rooms written out in words, as they are found (TypedIds.kt). */
class TypedIdsTest {
    private fun found(text: String) = typedIds(text).map { text.substring(it) }

    @Test
    fun addressesKeepTheirPortAndLeaveThePunctuation() {
        assertEquals(
            listOf("@bob:hs.org", "#clay:server.org", "@a-b:ex.org:8448", "#one:[::1]", "#a/b:127.0.0.1:38008", "@x:localhost", "@y:hs:80"),
            found("Ask (@bob:hs.org), see #clay:server.org.\n“@a-b:ex.org:8448”,<#one:[::1]> #a/b:127.0.0.1:38008! @x:localhost @y:hs:80"),
        )
    }

    @Test
    fun addressesInPagesAndCodeOfSeveralLinesAreNotTaken() {
        assertEquals(
            listOf("@Ann:hs.org", "#clay:server.org:8448"),
            found(
                "HTTPS://example.org/a,@abc:hs.org hTtp://example.org/a;#clay:hs.org WwW.example.org/b,@abc:hs.org\u00A0" +
                    "@Ann:hs.org… ``line\n@abc:hs.org `yes` and #clay:hs.org `` #clay:server.org:8448… " +
                    "```kotlin\n@abc:hs.org\n#clay:hs.org",
            ),
        )
    }

    @Test
    fun mailCodeAndWhatOnlyLooksLikeOneStayAsWritten() {
        assertEquals(
            listOf("#yes:valid.org"),
            found(
                "https://example.org/a,@abc:hs.org. mail@small.org:site.org @room #tag ` @a:b.org ` or `` #x:host.org `` " +
                    "\n```\n@b:foo.org\n#y:bar.org\n``` #yes:valid.org. #a:ex.org/path @b:ex.org:123456 @c:a.-b.url @d:a..b " +
                    "@n:b.org:65536 @e:123.345.456.789 @a:[::zz] @x:bad- @c:host.org:no @d:host.org:+80 " +
                    "@hint:https://example.com #12:30 @media:print #1:2.0 @${"a".repeat(253)}:h.org " +
                    "#x:${"a".repeat(64)}.example @a:${"h.".repeat(30_000)}org",
            ),
        )
    }
}
