package net.oele.smaltino.ui

import java.io.ByteArrayOutputStream
import java.util.zip.CRC32

/**
 * What a picture, a sound or a video says about where, when and by whom it was made, taken
 * out of it before it is sent: the camera's notes (EXIF, with the place among them), XMP and
 * IPTC, comments, tags of sounds, and the place and dates of videos, with their tracks of
 * timed metadata (where it was, moment by moment). Losslessly: the parts that hold such notes
 * are dropped, or blanked where the file must keep its length (MP4 and its kin, Matroska),
 * and nothing of the picture or the sound is coded again, so that quality, frames, timing and
 * transparency stay as they were.
 *
 * The same as the web app's (web/src/metadata.ts) and iOS's (MediaPrivacy/MediaMetadata.swift),
 * line for line where it can be; the sample files in tests/fixtures/metadata are stripped by
 * the tests of all three (MediaMetadataTest). Written from the formats' own specifications.
 */
object MediaMetadata {
    /**
     * `bytes` without their private metadata, if they are a kind of file this knows; as they
     * are otherwise, and where they are not as their kind says they should be. May change
     * `bytes` themselves (the kinds that keep their length) and give them back.
     *
     * A JPEG, PNG or WebP picture whose orientation note says it is to be turned keeps that
     * note alone, so that it is still shown upright; the app puts such a photo upright before
     * this, where it can.
     */
    fun withoutMetadata(bytes: ByteArray): ByteArray = try {
        stripped(bytes) ?: bytes
    } catch (_: RuntimeException) {
        // Something read beyond the end: not what its first bytes said it was.
        bytes
    }

    /** The orientation a JPEG, PNG or WebP picture's EXIF note gives (1 to 8), or 1 for none. */
    fun orientationOf(bytes: ByteArray): Int = try {
        val exif = when {
            isJpeg(bytes) -> jpegExif(bytes)
            isPng(bytes) -> pngExif(bytes)
            isRiff(bytes, "WEBP") -> webpExif(bytes)
            else -> null
        }
        exif?.let { tiffOrientation(tiffOf(it)) } ?: 1
    } catch (_: RuntimeException) {
        1
    }

    private fun stripped(b: ByteArray): ByteArray? = when {
        isJpeg(b) -> jpeg(b)
        isPng(b) -> png(b)
        ascii(b, 0, 6) == "GIF87a" || ascii(b, 0, 6) == "GIF89a" -> gif(b)
        isRiff(b, "WEBP") -> webp(b)
        isRiff(b, "WAVE") -> wave(b)
        ascii(b, 0, 4) == "OggS" -> ogg(b)
        ascii(b, 0, 4) == "fLaC" -> flac(b)
        ascii(b, 0, 3) == "ID3" -> id3(b)
        b.size > 4 && u8(b, 0) == 0x1a && u8(b, 1) == 0x45 && u8(b, 2) == 0xdf && u8(b, 3) == 0xa3 -> matroska(b)
        isBmff(b) -> bmff(b)
        isBmp(b) -> bmp(b)
        isMpegAudio(b) -> withoutTail(b)
        else -> null
    }

    // ---- Reading and writing ---------------------------------------------------------------

    /** The byte at `at`, from 0 to 255; throws beyond the end. */
    private fun u8(b: ByteArray, at: Int): Int = b[at].toInt() and 0xff

    /** The byte at `at`, or -1 beyond the end. */
    private fun at(b: ByteArray, at: Int): Int = if (at in b.indices) b[at].toInt() and 0xff else -1

    private fun ascii(b: ByteArray, at: Int, length: Int): String {
        val s = StringBuilder()
        var i = at
        while (i < at + length && i < b.size) s.append((b[i++].toInt() and 0xff).toChar())
        return s.toString()
    }

    private fun u16be(b: ByteArray, at: Int) = (u8(b, at) shl 8) or u8(b, at + 1)
    private fun u32be(b: ByteArray, at: Int): Long =
        (u8(b, at).toLong() shl 24) or (u8(b, at + 1).toLong() shl 16) or (u8(b, at + 2).toLong() shl 8) or u8(b, at + 3).toLong()
    private fun u16le(b: ByteArray, at: Int) = u8(b, at) or (u8(b, at + 1) shl 8)
    private fun u32le(b: ByteArray, at: Int): Long =
        u8(b, at).toLong() or (u8(b, at + 1).toLong() shl 8) or (u8(b, at + 2).toLong() shl 16) or (u8(b, at + 3).toLong() shl 24)

    /** A big-endian number of `size` bytes (0 to 8). */
    private fun uintbe(b: ByteArray, at: Int, size: Int): Long {
        var n = 0L
        for (i in 0 until size) n = (n shl 8) or u8(b, at + i).toLong()
        return n
    }

    private fun putU32le(b: ByteArray, at: Int, n: Long) {
        for (i in 0..3) b[at + i] = (n ushr (8 * i)).toByte()
    }

    private fun putU32be(b: ByteArray, at: Int, n: Long) {
        for (i in 0..3) b[at + i] = (n ushr (24 - 8 * i)).toByte()
    }

    private fun fill(b: ByteArray, from: Long, to: Long, value: Int = 0) {
        val start = from.coerceIn(0L, b.size.toLong()).toInt()
        val end = to.coerceIn(0L, b.size.toLong()).toInt()
        if (start < end) b.fill(value.toByte(), start, end)
    }

    private fun latin1(s: String) = s.toByteArray(Charsets.ISO_8859_1)

    /** `b` from `from` to `to`, made to fit within it. */
    private fun part(b: ByteArray, from: Int, to: Int): ByteArray = b.copyOfRange(from, to.coerceAtMost(b.size))

    private fun ByteArrayOutputStream.add(b: ByteArray, from: Int, to: Int) = write(b, from, to.coerceAtMost(b.size) - from)

    // ---- EXIF orientation ------------------------------------------------------------------

    /** The orientation in a TIFF structure's first directory (as EXIF is), or 1. */
    private fun tiffOrientation(tiff: ByteArray): Int {
        val little = ascii(tiff, 0, 2) == "II"
        if (!little && ascii(tiff, 0, 2) != "MM") return 1
        fun u16(at: Int) = if (little) u16le(tiff, at) else u16be(tiff, at)
        fun u32(at: Int) = if (little) u32le(tiff, at) else u32be(tiff, at)
        if (u16(2) != 42) return 1
        val directory = u32(4).toInt()
        val entries = u16(directory)
        for (i in 0 until entries) {
            val entry = directory + 2 + i * 12
            if (u16(entry) == 0x0112 && u16(entry + 2) == 3) {
                val value = u16(entry + 8)
                return if (value in 1..8) value else 1
            }
        }
        return 1
    }

    /** A TIFF structure that says only the orientation, as EXIF: all that is kept of a turned picture's notes. */
    private fun orientationTiff(orientation: Int) = byteArrayOf(
        0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation.toByte(), 0, 0, 0, 0, 0, 0,
    )

    /** The TIFF in an EXIF block that may start with "Exif\0\0". */
    private fun tiffOf(exif: ByteArray): ByteArray =
        if (ascii(exif, 0, 4) == "Exif" && at(exif, 4) == 0) exif.copyOfRange(6, exif.size) else exif

    // ---- JPEG ------------------------------------------------------------------------------

    private fun isJpeg(b: ByteArray) = b.size > 3 && u8(b, 0) == 0xff && u8(b, 1) == 0xd8 && u8(b, 2) == 0xff

    private fun jpegExif(b: ByteArray): ByteArray? {
        var i = 2
        while (i + 3 < b.size) {
            if (u8(b, i) != 0xff) return null
            while (at(b, i + 1) == 0xff) i++
            val marker = u8(b, i + 1)
            if (marker == 0xd9 || marker == 0xda) return null
            if (marker in 0xd0..0xd7 || marker == 0x01) {
                i += 2
                continue
            }
            val end = i + 2 + u16be(b, i + 2)
            if (marker == 0xe1 && ascii(b, i + 4, 4) == "Exif") return part(b, i + 10, end)
            i = end
        }
        return null
    }

    /**
     * A JPEG without its APP segments other than JFIF, the colour profile and Adobe's (which
     * says how its colours are coded), without comments, and without what follows its end
     * (the other pictures of an MPF file: depth, a gain map, a camera maker's own data).
     */
    private fun jpeg(b: ByteArray): ByteArray? {
        val out = ByteArrayOutputStream(b.size)
        out.add(b, 0, 2)
        var i = 2
        while (true) {
            if (i >= b.size) break
            if (u8(b, i) != 0xff) return null
            while (at(b, i + 1) == 0xff) i++
            val marker = u8(b, i + 1)
            if (marker == 0xd9) {
                out.add(b, i, i + 2)
                break
            }
            if (marker in 0xd0..0xd7 || marker == 0x01) {
                out.add(b, i, i + 2)
                i += 2
                continue
            }
            val end = i + 2 + u16be(b, i + 2)
            if (end > b.size) return null
            val payload = i + 4
            if (marker == 0xe1) {
                // EXIF (with the place, the camera, the times, a small copy), XMP: all of it,
                // but a turned picture's orientation.
                if (ascii(b, payload, 4) == "Exif") {
                    val orientation = tiffOrientation(part(b, payload + 6, end))
                    if (orientation != 1) {
                        val tiff = orientationTiff(orientation)
                        out.write(byteArrayOf(0xff.toByte(), 0xe1.toByte(), 0, (2 + 6 + tiff.size).toByte()))
                        out.write(latin1("Exif\u0000\u0000"))
                        out.write(tiff)
                    }
                }
            } else if (
                (marker == 0xe0 && ascii(b, payload, 5) == "JFIF\u0000") ||
                (marker == 0xe2 && ascii(b, payload, 12) == "ICC_PROFILE\u0000") ||
                (marker == 0xee && ascii(b, payload, 5) == "Adobe") ||
                ((marker < 0xe0 || marker > 0xef) && marker != 0xfe)
            ) {
                out.add(b, i, end)
            }
            i = end
            if (marker == 0xda) {
                // The coded picture, to the next marker: 0xff 0x00 is a 0xff of the picture,
                // and the restart markers are part of it.
                val from = i
                while (i < b.size) {
                    if (u8(b, i) != 0xff) {
                        i++
                        continue
                    }
                    var next = i + 1
                    while (at(b, next) == 0xff) next++
                    if (next >= b.size) {
                        i = b.size
                        break
                    }
                    val after = u8(b, next)
                    if (after == 0 || after in 0xd0..0xd7) {
                        i = next + 1
                        continue
                    }
                    break
                }
                out.add(b, from, i)
            }
        }
        return out.toByteArray()
    }

    // ---- PNG -------------------------------------------------------------------------------

    private fun isPng(b: ByteArray) = b.size > 8 && u8(b, 0) == 0x89 && ascii(b, 1, 3) == "PNG" &&
        u8(b, 4) == 0x0d && u8(b, 5) == 0x0a && u8(b, 6) == 0x1a && u8(b, 7) == 0x0a

    /** The chunks a PNG keeps besides its critical ones: how it is drawn, its colours, its frames. */
    private val PNG_KEPT = setOf(
        "tRNS", "gAMA", "cHRM", "sRGB", "iCCP", "cICP", "mDCv", "cLLi", "sBIT", "bKGD", "hIST", "sPLT", "pHYs", "acTL", "fcTL", "fdAT",
    )

    private fun pngExif(b: ByteArray): ByteArray? {
        var i = 8
        while (i + 12 <= b.size) {
            val length = u32be(b, i).toInt()
            if (ascii(b, i + 4, 4) == "eXIf") return part(b, i + 8, i + 8 + length)
            i += 12 + length
        }
        return null
    }

    /** A PNG without its words (tEXt, zTXt, iTXt), EXIF, time and other notes. */
    private fun png(b: ByteArray): ByteArray? {
        val out = ByteArrayOutputStream(b.size)
        out.add(b, 0, 8)
        var i = 8
        while (i + 12 <= b.size) {
            val length = u32be(b, i)
            val kind = ascii(b, i + 4, 4)
            val end = i + 12 + length
            if (end > b.size) return null
            val critical = u8(b, i + 4) and 0x20 == 0
            if (critical || kind in PNG_KEPT) {
                out.add(b, i, end.toInt())
            } else if (kind == "eXIf") {
                val orientation = tiffOrientation(tiffOf(part(b, i + 8, i + 8 + length.toInt())))
                if (orientation != 1) out.write(pngChunk("eXIf", orientationTiff(orientation)))
            }
            i = end.toInt()
            if (kind == "IEND") break
        }
        return out.toByteArray()
    }

    private fun pngChunk(kind: String, data: ByteArray): ByteArray {
        val chunk = ByteArray(12 + data.size)
        putU32be(chunk, 0, data.size.toLong())
        latin1(kind).copyInto(chunk, 4)
        data.copyInto(chunk, 8)
        val crc = CRC32().apply { update(chunk, 4, 4 + data.size) }.value
        putU32be(chunk, 8 + data.size, crc)
        return chunk
    }

    // ---- GIF -------------------------------------------------------------------------------

    /** After `at`, the end of a run of sub-blocks (past its empty one). */
    private fun subBlocksEnd(b: ByteArray, at: Int): Int {
        var i = at
        while (true) {
            val size = u8(b, i)
            i += 1 + size
            if (size == 0) return i
        }
    }

    /**
     * A GIF without its comments and its application blocks (XMP, a program's own), but the
     * one that says how often it plays (NETSCAPE2.0, or ANIMEXTS1.0, which says the same);
     * every frame, with its timing, as it was.
     */
    private fun gif(b: ByteArray): ByteArray? {
        val out = ByteArrayOutputStream(b.size)
        val packed = u8(b, 10)
        var i = 13 + if (packed and 0x80 != 0) 3 shl ((packed and 7) + 1) else 0
        out.add(b, 0, i)
        while (true) {
            // (Some programs leave out the trailer at the end.)
            val kind = if (i < b.size) u8(b, i) else 0x3b
            if (kind == 0x3b) {
                out.write(0x3b)
                break
            }
            if (kind == 0x2c) {
                val local = u8(b, i + 9)
                val data = i + 10 + if (local and 0x80 != 0) 3 shl ((local and 7) + 1) else 0
                val end = subBlocksEnd(b, data + 1)
                out.add(b, i, end)
                i = end
            } else if (kind == 0x21) {
                val label = u8(b, i + 1)
                val end = subBlocksEnd(b, i + 2)
                val loop = label == 0xff && u8(b, i + 2) == 11 && ascii(b, i + 3, 11).let { it == "NETSCAPE2.0" || it == "ANIMEXTS1.0" }
                // A frame's timing and what is drawn: kept; comments and other applications' blocks not.
                if (label == 0xf9 || label == 0x01 || loop) out.add(b, i, end)
                i = end
            } else {
                return null
            }
        }
        return out.toByteArray()
    }

    // ---- RIFF: WebP and WAVE ---------------------------------------------------------------

    private fun isRiff(b: ByteArray, form: String) = b.size >= 12 && ascii(b, 0, 4) == "RIFF" && ascii(b, 8, 4) == form

    private class Chunk(val kind: String, val start: Int, val size: Int, val end: Int)

    /** The chunks of a RIFF file: their kind, where they start and end (padding included). */
    private fun riffChunks(b: ByteArray): List<Chunk> {
        // (A file written as it was recorded may say 0, or more than there is.)
        val said = 8 + u32le(b, 4)
        val last = if (said < 12) b.size else minOf(b.size.toLong(), said).toInt()
        val chunks = mutableListOf<Chunk>()
        var i = 12
        while (i + 8 <= last) {
            val size = u32le(b, i + 4)
            val end = minOf(last.toLong(), i + 8 + size + (size and 1)).toInt()
            chunks += Chunk(ascii(b, i, 4), i, size.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(), end)
            i = end
        }
        return chunks
    }

    private fun riff(form: String, chunks: List<ByteArray>): ByteArray {
        val length = chunks.sumOf { it.size } + 12
        val out = ByteArray(length)
        latin1("RIFF").copyInto(out, 0)
        putU32le(out, 4, (length - 8).toLong())
        latin1(form).copyInto(out, 8)
        var at = 12
        for (chunk in chunks) {
            chunk.copyInto(out, at)
            at += chunk.size
        }
        return out
    }

    private fun riffChunk(kind: String, data: ByteArray): ByteArray {
        val chunk = ByteArray(8 + data.size + (data.size and 1))
        latin1(kind).copyInto(chunk, 0)
        putU32le(chunk, 4, data.size.toLong())
        data.copyInto(chunk, 8)
        return chunk
    }

    private fun webpExif(b: ByteArray): ByteArray? =
        riffChunks(b).firstOrNull { it.kind == "EXIF" }?.let { tiffOf(part(b, it.start + 8, it.start + 8 + it.size)) }

    /** A WebP picture without its EXIF and XMP; its frames (ANIM, ANMF), transparency and colour profile kept. */
    private fun webp(b: ByteArray): ByteArray? {
        val kept = mutableListOf<ByteArray>()
        var header: ByteArray? = null
        var orientation = 1
        for (chunk in riffChunks(b)) {
            when (chunk.kind) {
                "VP8X" -> part(b, chunk.start, chunk.end).also { header = it; kept += it }
                "VP8 ", "VP8L", "ICCP", "ANIM", "ANMF", "ALPH" -> kept += part(b, chunk.start, chunk.end)
                "EXIF" -> orientation = tiffOrientation(tiffOf(part(b, chunk.start + 8, chunk.start + 8 + chunk.size)))
            }
        }
        // Without a picture found, it is not what this knows: as it is.
        if (kept.none { ascii(it, 0, 4) in setOf("VP8 ", "VP8L", "ANMF") }) return null
        if (orientation != 1) kept += riffChunk("EXIF", orientationTiff(orientation))
        header?.let {
            // Its flags: no XMP, and EXIF only for the orientation kept.
            it[8] = ((u8(it, 8) and 0x0c.inv()) or (if (orientation != 1) 0x08 else 0)).toByte()
        }
        return riff("WEBP", kept)
    }

    /** The chunks a WAVE file keeps: its sound, how it is coded, and where its cues and loops are. */
    private val WAVE_KEPT = setOf("fmt ", "fact", "data", "cue ", "plst", "smpl", "inst")

    /** A WAVE file without its LIST (INFO: name, artist, date, program; labels), ID3, bext, iXML and XMP chunks. */
    private fun wave(b: ByteArray): ByteArray? {
        val kept = riffChunks(b).filter { it.kind in WAVE_KEPT }.map { part(b, it.start, it.end) }
        if (kept.none { ascii(it, 0, 4) == "data" }) return null
        return riff("WAVE", kept)
    }

    // ---- BMP -------------------------------------------------------------------------------

    private fun isBmp(b: ByteArray) = b.size > 30 && u8(b, 0) == 0x42 && u8(b, 1) == 0x4d &&
        u32le(b, 14) in setOf(12L, 40L, 52L, 56L, 64L, 108L, 124L)

    /**
     * A BMP holds no notes, but its fifth version can name a colour profile by a path to a
     * file, which may hold the user's name: such a picture is said to be sRGB instead (as a
     * linked profile is not read by anything that shows a BMP) and the path blanked.
     */
    private fun bmp(b: ByteArray): ByteArray? {
        if (u32le(b, 14) < 124 || ascii(b, 14 + 56, 4) != "KNIL") return null
        latin1("BGRs").copyInto(b, 14 + 56)
        val at = 14 + u32le(b, 14 + 112)
        fill(b, at, at + u32le(b, 14 + 116))
        putU32le(b, 14 + 112, 0)
        putU32le(b, 14 + 116, 0)
        return b
    }

    // ---- ISO base media: MP4, MOV, M4A, 3GP, HEIF, AVIF ------------------------------------

    private val BMFF_FIRST = setOf("ftyp", "moov", "mdat", "free", "skip", "wide", "pnot")

    private fun isBmff(b: ByteArray) = b.size >= 12 && ascii(b, 4, 4) in BMFF_FIRST

    private val XMP_UUID = intArrayOf(0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac)

    private class Box(val kind: String, val start: Int, val body: Int, val end: Int)

    /** The boxes between `from` and `to`. */
    private fun boxes(b: ByteArray, from: Int, to: Int): List<Box> {
        val found = mutableListOf<Box>()
        var i = from
        while (i + 8 <= to) {
            var size = u32be(b, i)
            var body = i + 8
            if (size == 1L) {
                size = uintbe(b, i + 8, 8)
                body = i + 16
            } else if (size == 0L) {
                size = (to - i).toLong()
            }
            if (size < body - i || i + size > to) break
            found += Box(ascii(b, i + 4, 4), i, body, (i + size).toInt())
            i += size.toInt()
        }
        return found
    }

    /** A box made a `free` one, its contents blanked: what it held is gone, and nothing moves. */
    private fun blank(b: ByteArray, box: Box) {
        latin1("free").copyInto(b, box.start + 4)
        fill(b, box.body.toLong(), box.end.toLong())
    }

    /**
     * MP4 and its kin without their notes: the user data (udta: place, title, artist, the
     * program; iTunes's tags), QuickTime's metadata (meta: place, the device, its software,
     * when), XMP, and the times the movie, its tracks and their media were made and changed;
     * the samples of its tracks of timed metadata (the place, moment by moment); in a HEIF or
     * AVIF picture, its EXIF and XMP items. In place: their boxes become `free` ones of the
     * same length, and samples zeros, so that every offset into the file holds.
     */
    private fun bmff(b: ByteArray): ByteArray {
        bmffWalk(b, 0, b.size)
        timedMetadata(b)
        return b
    }

    private fun bmffWalk(b: ByteArray, from: Int, to: Int) {
        for (box in boxes(b, from, to)) {
            when (box.kind) {
                "moov", "trak", "mdia", "minf", "moof", "traf" -> bmffWalk(b, box.body, box.end)
                "mvhd", "tkhd", "mdhd" -> {
                    // When it was made and last changed: 32 bits each, or 64 in version 1.
                    val wide = at(b, box.body) == 1
                    fill(b, box.body + 4L, box.body + 4L + if (wide) 16 else 8)
                }
                "udta" -> blank(b, box)
                "meta" -> if (handlerOf(b, box) == "pict") heifItems(b, box) else blank(b, box)
                "uuid" -> if (XMP_UUID.indices.all { at(b, box.body + it) == XMP_UUID[it] }) blank(b, box)
                // What a program left there.
                "free", "skip" -> fill(b, box.body.toLong(), box.end.toLong())
            }
        }
    }

    /** Where a `meta` box's children start: after its version and flags (ISO), or at once (QuickTime). */
    private fun metaChildren(b: ByteArray, meta: Box) = if (ascii(b, meta.body + 4, 4) == "hdlr") meta.body else meta.body + 4

    private fun handlerOf(b: ByteArray, meta: Box): String? =
        boxes(b, metaChildren(b, meta), meta.end).firstOrNull { it.kind == "hdlr" }?.let { ascii(b, it.body + 8, 4) }

    /** XMP that says nothing. */
    private val EMPTY_XMP = latin1("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>")

    private val XMP_CONTENT = Regex("rdf\\+xml|xmp", RegexOption.IGNORE_CASE)

    /**
     * The EXIF and XMP items of a HEIF (HEIC, AVIF) picture, blanked where they are kept:
     * EXIF with zeros, XMP with an empty packet and spaces.
     */
    private fun heifItems(b: ByteArray, meta: Box) {
        val notes = mutableMapOf<Long, Int>()
        var iloc: Box? = null
        var idat: Box? = null
        for (box in boxes(b, metaChildren(b, meta), meta.end)) {
            when (box.kind) {
                "iloc" -> iloc = box
                "idat" -> idat = box
                "iinf" -> {
                    val version = u8(b, box.body)
                    val first = box.body + 4 + if (version == 0) 2 else 4
                    for (entry in boxes(b, first, box.end)) {
                        if (entry.kind != "infe") continue
                        val v = u8(b, entry.body)
                        var at = entry.body + 4
                        if (v >= 2) {
                            val id = if (v == 2) u16be(b, at).toLong() else u32be(b, at)
                            at += (if (v == 2) 2 else 4) + 2
                            val type = ascii(b, at, 4)
                            at += 4
                            while (u8(b, at) != 0) at++ // its name
                            val content = if (type == "mime") cString(b, at + 1, entry.end) else ""
                            if (type == "Exif") notes[id] = 0 else if (XMP_CONTENT.containsMatchIn(content)) notes[id] = 0x20
                        } else {
                            val id = u16be(b, at).toLong()
                            at += 4
                            while (u8(b, at) != 0) at++
                            if (XMP_CONTENT.containsMatchIn(cString(b, at + 1, entry.end))) notes[id] = 0x20
                        }
                    }
                }
            }
        }
        val locations = iloc ?: return
        if (notes.isEmpty()) return
        val version = u8(b, locations.body)
        var at = locations.body + 4
        val offsetSize = u8(b, at) shr 4
        val lengthSize = u8(b, at) and 15
        val baseSize = u8(b, at + 1) shr 4
        val indexSize = if (version == 1 || version == 2) u8(b, at + 1) and 15 else 0
        at += 2
        val count = if (version < 2) u16be(b, at).toLong() else u32be(b, at)
        at += if (version < 2) 2 else 4
        for (item in 0L until count) {
            val id = if (version < 2) u16be(b, at).toLong() else u32be(b, at)
            at += if (version < 2) 2 else 4
            val method = if (version == 1 || version == 2) u16be(b, at) and 15 else 0
            if (version == 1 || version == 2) at += 2
            val reference = u16be(b, at)
            at += 2
            val base = uintbe(b, at, baseSize)
            at += baseSize
            val extents = u16be(b, at)
            at += 2
            repeat(extents) {
                at += indexSize
                val offset = uintbe(b, at, offsetSize)
                at += offsetSize
                val length = uintbe(b, at, lengthSize)
                at += lengthSize
                val value = notes[id] ?: return@repeat
                if (reference != 0 || length == 0L) return@repeat
                val data = idat
                val from = if (method == 0) base + offset else if (method == 1 && data != null) data.body + base + offset else return@repeat
                val end = minOf(if (method == 0) b.size.toLong() else data!!.end.toLong(), from + length)
                fill(b, from, end, value)
                if (value == 0x20 && end - from >= EMPTY_XMP.size) EMPTY_XMP.copyInto(b, from.toInt())
            }
        }
    }

    private fun cString(b: ByteArray, at: Int, end: Int): String {
        val s = StringBuilder()
        var i = at
        while (i < end && i < b.size && b[i].toInt() != 0) s.append((b[i++].toInt() and 0xff).toChar())
        return s.toString()
    }

    // ---- Timed metadata tracks of MP4 and MOV ----------------------------------------------

    /** The media handlers of tracks of timed metadata: ISO's and QuickTime's, and camera motion's. */
    private val METADATA_HANDLERS = setOf("meta", "camm")

    /** Their sample descriptions, whatever the handler: boxed (as an iPhone writes), text, XML, URI, camera motion, GoPro's. */
    private val METADATA_ENTRIES = setOf("mebx", "mett", "metx", "urim", "camm", "gpmd")

    /**
     * A movie's tracks of timed metadata blanked: what a device writes beside the pictures and
     * the sound as it records, moment by moment (an iPhone: where it is, faces, how it is held;
     * a GoPro or a drone: its GPS; a 360° camera: its motion and place). Each sample of such a
     * track is made zeros where it lies, whether the movie's tables (stbl) or its fragments
     * (moof) say where that is, and a boxed track's description loses the names of what it
     * held. The track stays, with as many samples at the same times, so that nothing else
     * moves. Pictures, sound, subtitles, chapters and time codes are left as they are.
     */
    private fun timedMetadata(b: ByteArray) {
        // A sample is blanked only within the media data: whatever a table says, no box is touched.
        val data = mutableListOf<LongArray>()
        var moov: Box? = null
        for (box in boxes(b, 0, b.size)) {
            if (box.kind == "mdat") data += longArrayOf(box.body.toLong(), box.end.toLong())
            else if (box.kind == "moov" && moov == null) moov = box
        }
        val movie = moov ?: return
        val timed = mutableSetOf<Long>()
        // Each track's sample size in fragments where they say none (trex).
        val sizes = mutableMapOf<Long, Long>()
        for (box in boxes(b, movie.body, movie.end)) {
            if (box.kind == "trak") {
                timedTrack(b, box, data)?.let { timed += it }
            } else if (box.kind == "mvex") {
                for (trex in boxes(b, box.body, box.end)) {
                    if (trex.kind == "trex") sizes[u32be(b, trex.body + 4)] = u32be(b, trex.body + 16)
                }
            }
        }
        if (timed.isEmpty()) return
        for (box in boxes(b, 0, b.size)) {
            if (box.kind == "moof") fragmentSamples(b, box, timed, sizes, data)
        }
    }

    /**
     * The ID of a track of timed metadata whose samples are in this file, with those its tables
     * place blanked, and the keys of its boxed descriptions; nothing for any other track.
     */
    private fun timedTrack(b: ByteArray, trak: Box, data: List<LongArray>): Long? {
        var id: Long? = null
        var handler = ""
        var local = true
        var stbl: Box? = null
        for (box in boxes(b, trak.body, trak.end)) {
            // (After its version and flags, and when it was made and changed: 32 bits each, or 64.)
            if (box.kind == "tkhd") id = u32be(b, box.body + if (u8(b, box.body) == 1) 20 else 12)
            if (box.kind != "mdia") continue
            for (media in boxes(b, box.body, box.end)) {
                if (media.kind == "hdlr") handler = ascii(b, media.body + 8, 4)
                if (media.kind != "minf") continue
                for (part in boxes(b, media.body, media.end)) {
                    if (part.kind == "stbl") stbl = part
                    else if (part.kind == "dinf") local = selfContained(b, part)
                }
            }
        }
        val track = id ?: return null
        val sampleTable = stbl ?: return null
        val tables = mutableMapOf<String, Box>()
        for (box in boxes(b, sampleTable.body, sampleTable.end)) if (box.kind !in tables) tables[box.kind] = box
        val stsd = tables["stsd"]
        val entries = if (stsd != null) boxes(b, stsd.body + 8, stsd.end) else emptyList()
        if (handler !in METADATA_HANDLERS && entries.none { it.kind in METADATA_ENTRIES }) return null
        for (entry in entries) if (entry.kind == "mebx") withoutKeys(b, entry)
        // (Samples in another file, which a reference names, are not this file's to blank.)
        if (!local) return null
        tableSamples(b, tables, data)
        return track
    }

    /** Whether every data reference of a track says its samples are in this file. */
    private fun selfContained(b: ByteArray, dinf: Box): Boolean {
        for (dref in boxes(b, dinf.body, dinf.end)) {
            if (dref.kind != "dref") continue
            for (entry in boxes(b, dref.body + 8, dref.end)) if (u8(b, entry.body + 3) and 1 == 0) return false
        }
        return true
    }

    /**
     * A boxed metadata description (mebx) without the names of what its samples hold (the
     * place, the device's own notes): its key table left empty, and what it held a `free` box
     * of zeros.
     */
    private fun withoutKeys(b: ByteArray, entry: Box) {
        // After the sample entry's six reserved bytes and its data reference.
        for (box in boxes(b, entry.body + 8, entry.end)) {
            if (box.kind != "keys" || box.body != box.start + 8 || box.end - box.body < 8) continue
            putU32be(b, box.start, 8)
            putU32be(b, box.body, (box.end - box.body).toLong())
            latin1("free").copyInto(b, box.body + 4)
            fill(b, box.body + 8L, box.end.toLong())
        }
    }

    /** Zeros from `from` to `to`, as far as that lies within the media data. */
    private fun blankData(b: ByteArray, from: Long, to: Long, data: List<LongArray>) {
        for ((start, end) in data) fill(b, maxOf(from, start), minOf(to, end))
    }

    /** How many samples a track has, where their sizes are and in how many bits each (stsz, or stz2); `every` where all are as large. */
    private class Sizes(val count: Long, val every: Long, val first: Int, val bits: Int)

    private fun sampleSizes(b: ByteArray, box: Box?): Sizes? {
        if (box == null) return null
        val count = u32be(b, box.body + 8)
        val first = box.body + 12
        val every = if (box.kind == "stsz") u32be(b, box.body + 4) else 0L
        val bits = if (box.kind == "stsz") 32 else u8(b, box.body + 7)
        if (bits != 4 && bits != 8 && bits != 16 && bits != 32) return null
        return Sizes(if (every != 0L) count else minOf(count, (box.end - first).toLong() * 8 / bits), every, first, bits)
    }

    /** How large the sample `s` is (counting from 0). */
    private fun sizeOf(b: ByteArray, sizes: Sizes, s: Long): Long = when (sizes.bits) {
        4 -> ((u8(b, sizes.first + (s shr 1).toInt()) shr (if (s and 1L == 1L) 0 else 4)) and 15).toLong()
        8 -> u8(b, sizes.first + s.toInt()).toLong()
        16 -> u16be(b, sizes.first + s.toInt() * 2).toLong()
        else -> u32be(b, sizes.first + s.toInt() * 4)
    }

    /** The samples a track's tables place blanked: chunk by chunk (stco or co64), so many in each (stsc), each so large. */
    private fun tableSamples(b: ByteArray, tables: Map<String, Box>, data: List<LongArray>) {
        val stsc = tables["stsc"] ?: return
        val stco = tables["stco"] ?: tables["co64"] ?: return
        val sizes = sampleSizes(b, tables["stsz"] ?: tables["stz2"]) ?: return
        val wide = stco.kind == "co64"
        val chunks = minOf(u32be(b, stco.body + 4), (stco.end - stco.body - 8).toLong() / if (wide) 8 else 4)
        val runs = minOf(u32be(b, stsc.body + 4), (stsc.end - stsc.body - 8).toLong() / 12)
        var run = 0L
        var sample = 0L
        var chunk = 0L
        while (chunk < chunks && runs > 0 && sample < sizes.count) {
            // The run this chunk is in: the last that starts at it or before it (counting from 1).
            while (run + 1 < runs && u32be(b, stsc.body + 8 + (run.toInt() + 1) * 12) <= chunk + 1) run++
            val each = u32be(b, stsc.body + 8 + run.toInt() * 12 + 4)
            var at = if (wide) uintbe(b, stco.body + 8 + chunk.toInt() * 8, 8) else u32be(b, stco.body + 8 + chunk.toInt() * 4)
            chunk++
            if (sizes.every != 0L) {
                val these = minOf(each, sizes.count - sample)
                blankData(b, at, at + minOf(these, b.size.toLong()) * minOf(sizes.every, b.size.toLong()), data)
                sample += these
                continue
            }
            var i = 0L
            while (i < each && sample < sizes.count) {
                val size = sizeOf(b, sizes, sample)
                blankData(b, at, at + size, data)
                at += size
                i++
                sample++
            }
        }
    }

    /**
     * The samples of tracks of timed metadata in a movie fragment blanked: where each track
     * fragment's runs (trun) put them, from where its header (tfhd) says its data start, with
     * the sizes the runs, the header or the movie (trex) give.
     */
    private fun fragmentSamples(b: ByteArray, moof: Box, timed: Set<Long>, sizes: Map<Long, Long>, data: List<LongArray>) {
        // Without a start of its own, a track fragment's data start where the one before it
        // ended, the first one's at the fragment.
        var end = moof.start.toLong()
        for (traf in boxes(b, moof.body, moof.end)) {
            if (traf.kind != "traf") continue
            var base = end
            var at = base
            var id = -1L
            var size = 0L
            for (box in boxes(b, traf.body, traf.end)) {
                if (box.kind == "tfhd") {
                    val flags = uintbe(b, box.body + 1, 3)
                    id = u32be(b, box.body + 4)
                    var field = box.body + 8
                    if (flags and 0x1L != 0L) {
                        base = uintbe(b, field, 8)
                        field += 8
                    } else if (flags and 0x20000L != 0L) {
                        base = moof.start.toLong()
                    }
                    if (flags and 0x2L != 0L) field += 4
                    if (flags and 0x8L != 0L) field += 4
                    size = if (flags and 0x10L != 0L) u32be(b, field) else sizes[id] ?: 0L
                    at = base
                } else if (box.kind == "trun") {
                    val flags = uintbe(b, box.body + 1, 3)
                    val count = u32be(b, box.body + 4)
                    var field = box.body + 8
                    if (flags and 0x1L != 0L) {
                        at = base + u32be(b, field).toInt()
                        field += 4
                    }
                    if (flags and 0x4L != 0L) field += 4
                    val blank = id in timed
                    if (flags and 0x200L == 0L) {
                        // All as large as the header or the movie says.
                        val length = minOf(count, b.size.toLong()) * minOf(size, b.size.toLong())
                        if (blank) blankData(b, at, at + length, data)
                        at += length
                        continue
                    }
                    // Each sample's duration, size, flags and time offset, those the flags say are there.
                    val each = 4 * listOf(0x100L, 0x200L, 0x400L, 0x800L).count { flags and it != 0L }
                    val before = if (flags and 0x100L != 0L) 4 else 0
                    val listed = minOf(count, (box.end - field).toLong() / each)
                    for (i in 0 until listed.toInt()) {
                        val length = u32be(b, field + i * each + before)
                        if (blank) blankData(b, at, at + length, data)
                        at += length
                    }
                }
            }
            end = at
        }
    }

    // ---- Ogg: Opus and Vorbis --------------------------------------------------------------

    private class Page(val start: Int, val end: Int, val serial: Long, val sequence: Long, val lacing: IntArray, val data: Int)

    private fun oggPages(b: ByteArray): List<Page>? {
        val pages = mutableListOf<Page>()
        var i = 0
        while (i < b.size) {
            if (ascii(b, i, 4) != "OggS" || i + 27 > b.size) return null
            val count = u8(b, i + 26)
            if (i + 27 + count > b.size) return null
            val lacing = IntArray(count) { u8(b, i + 27 + it) }
            val data = i + 27 + count
            val end = data + lacing.sum()
            if (end > b.size) return null
            pages += Page(i, end, u32le(b, i + 14), u32le(b, i + 18), lacing, data)
            i = end
        }
        return pages
    }

    private val OGG_CRC = IntArray(256) { n ->
        var c = n shl 24
        repeat(8) { c = if (c and 0x80000000.toInt() != 0) (c shl 1) xor 0x04c11db7 else c shl 1 }
        c
    }

    /** The CRC of an Ogg page: polynomial 0x04c11db7, not reflected, from 0. */
    private fun oggCrc(page: ByteArray): Long {
        var crc = 0
        for (value in page) crc = OGG_CRC[((crc ushr 24) xor (value.toInt() and 0xff)) and 0xff] xor (crc shl 8)
        return crc.toLong() and 0xffffffffL
    }

    private fun oggPage(type: Int, granule: ByteArray, serial: Long, sequence: Long, lacing: IntArray, body: ByteArray): ByteArray {
        val page = ByteArray(27 + lacing.size + body.size)
        latin1("OggS").copyInto(page, 0)
        page[5] = type.toByte()
        granule.copyInto(page, 6)
        putU32le(page, 14, serial)
        putU32le(page, 18, sequence)
        page[26] = lacing.size.toByte()
        lacing.forEachIndexed { index, value -> page[27 + index] = value.toByte() }
        body.copyInto(page, 27 + lacing.size)
        putU32le(page, 22, oggCrc(page))
        return page
    }

    /** A page made again with another sequence number. */
    private fun renumbered(b: ByteArray, page: Page, sequence: Long): ByteArray {
        val copy = b.copyOfRange(page.start, page.end)
        putU32le(copy, 18, sequence)
        putU32le(copy, 22, 0)
        putU32le(copy, 22, oggCrc(copy))
        return copy
    }

    private class Stream(val headers: Int, val magic: String) {
        var packets = 0
        val gathered = mutableListOf<Page>()
        var partial = ByteArrayOutputStream()
        val done = mutableListOf<ByteArray>()
        var shift = 0L
    }

    /**
     * An Ogg file whose Opus or Vorbis streams have their comments taken out (title, artist,
     * the date, a cover picture, anything a program wrote), keeping the name of the encoder
     * that the format asks for. The comment header is laid on new pages, and the pages after
     * it numbered again; the sound itself is not touched.
     */
    private fun ogg(b: ByteArray): ByteArray? {
        val pages = oggPages(b) ?: return null
        val streams = mutableMapOf<Long, Stream?>()
        val out = ByteArrayOutputStream(b.size)
        var changed = false
        for (page in pages) {
            if (page.serial !in streams) {
                val first = ascii(b, page.data, 8)
                streams[page.serial] = when {
                    first == "OpusHead" -> Stream(2, "OpusTags")
                    first.startsWith("\u0001vorbis") -> Stream(3, "\u0003vorbis")
                    else -> null
                }
            }
            val stream = streams[page.serial]
            if (stream == null) {
                out.add(b, page.start, page.end)
                continue
            }
            if (stream.packets >= stream.headers) {
                // Past the headers: as it was, numbered on where the new header pages left off.
                if (stream.shift == 0L) out.add(b, page.start, page.end) else out.write(renumbered(b, page, page.sequence + stream.shift))
                continue
            }
            if (stream.packets == 0) {
                // The first page holds the first header alone.
                out.add(b, page.start, page.end)
                stream.packets = if (page.lacing.any { it < 255 }) 1 else 0
                continue
            }
            // A page of the other headers: gathered, and made again once they are all there.
            stream.gathered += page
            var at = page.data
            for (value in page.lacing) {
                if (stream.packets >= stream.headers) return null // (sound on a page of headers)
                stream.partial.write(b, at, value)
                at += value
                if (value < 255) {
                    stream.done += stream.partial.toByteArray()
                    stream.partial = ByteArrayOutputStream()
                    stream.packets++
                }
            }
            if (stream.packets < stream.headers) continue
            val replacement = withoutComments(stream.done[0], stream.magic)
            if (replacement == null) {
                for (one in stream.gathered) out.add(b, one.start, one.end)
                continue
            }
            changed = true
            val first = stream.gathered[0]
            val made = paged(listOf(replacement) + stream.done.drop(1), first.serial, first.sequence)
            for (one in made) out.write(one)
            stream.shift = (made.size - stream.gathered.size).toLong()
        }
        return if (changed) out.toByteArray() else null
    }

    /** A comment header with the encoder's name and nothing else; nothing where it has nothing else already. */
    private fun withoutComments(packet: ByteArray, magic: String): ByteArray? {
        if (ascii(packet, 0, magic.length) != magic) return null
        val vendor = u32le(packet, magic.length)
        val count = magic.length + 4 + vendor
        if (count + 4 > packet.size) return null
        val vorbis = magic == "\u0003vorbis"
        val extra = if (vorbis) 1 else 0
        if (u32le(packet, count.toInt()) == 0L && packet.size.toLong() == count + 4 + extra) return null
        val made = ByteArray(count.toInt() + 4 + extra)
        packet.copyInto(made, 0, 0, count.toInt())
        // No comments; Vorbis's framing bit after them.
        if (vorbis) made[count.toInt() + 4] = 1
        return made
    }

    /** Packets of headers laid on pages, from `sequence` on: each at most 255 segments, granule 0 where a packet ends. */
    private fun paged(packets: List<ByteArray>, serial: Long, sequence: Long): List<ByteArray> {
        class Segment(val value: Int, val packet: Int, val at: Int)
        val segments = mutableListOf<Segment>()
        packets.forEachIndexed { index, packet ->
            var left = packet.size
            var at = 0
            while (true) {
                val value = minOf(255, left)
                segments += Segment(value, index, at)
                at += value
                left -= value
                if (value < 255) break
            }
        }
        val pages = mutableListOf<ByteArray>()
        var continued = false
        for (these in segments.chunked(255)) {
            val body = ByteArrayOutputStream()
            for (s in these) body.write(packets[s.packet], s.at, s.value)
            val ends = these.any { it.value < 255 }
            val granule = ByteArray(8) { if (ends) 0 else 0xff.toByte() }
            pages += oggPage(if (continued) 1 else 0, granule, serial, sequence + pages.size, IntArray(these.size) { these[it].value }, body.toByteArray())
            continued = these.last().value == 255
        }
        return pages
    }

    // ---- MP3 and others with ID3; FLAC -----------------------------------------------------

    /** Without the ID3v2 tags at its start (title, artist, pictures, comments, ...) and, for MPEG sound, those at its end. */
    private fun id3(b: ByteArray): ByteArray? {
        var at = 0
        while (ascii(b, at, 3) == "ID3") {
            val size = (u8(b, at + 6) shl 21) or (u8(b, at + 7) shl 14) or (u8(b, at + 8) shl 7) or u8(b, at + 9)
            at += 10 + size + if (u8(b, at + 5) and 0x10 != 0) 10 else 0
        }
        if (at > b.size) return null
        val rest = b.copyOfRange(at, b.size)
        return stripped(rest) ?: rest
    }

    private fun isMpegAudio(b: ByteArray) = b.size > 4 && u8(b, 0) == 0xff && u8(b, 1) and 0xe0 == 0xe0

    /** MPEG sound without the tags at its end: ID3v1 (and its extension), APEv2, Lyrics3. */
    private fun withoutTail(b: ByteArray): ByteArray {
        var end = b.size
        repeat(3) {
            if (end >= 128 && ascii(b, end - 128, 3) == "TAG") {
                end -= 128
                if (end >= 227 && ascii(b, end - 227, 4) == "TAG+") end -= 227
            }
            if (end >= 32 && ascii(b, end - 32, 8) == "APETAGEX") {
                val size = u32le(b, end - 32 + 12)
                val header = if (u32le(b, end - 32 + 20) and 0x80000000L != 0L) 32 else 0
                if (size + header <= end) end -= (size + header).toInt()
            }
            if (end >= 15 && ascii(b, end - 9, 9) == "LYRICS200") {
                val size = ascii(b, end - 15, 6).toIntOrNull()
                if (size != null && size >= 0 && size + 15 <= end) end -= size + 15
            }
        }
        return if (end == b.size) b else b.copyOfRange(0, end)
    }

    /** A FLAC file with only the blocks that playing it needs: its description, seek table and cue sheet. */
    private fun flac(b: ByteArray): ByteArray? {
        val kept = mutableListOf<ByteArray>()
        var at = 4
        while (true) {
            val header = u8(b, at)
            val end = at + 4 + ((u8(b, at + 1) shl 16) or (u8(b, at + 2) shl 8) or u8(b, at + 3))
            if (end > b.size) return null
            val type = header and 0x7f
            if (type == 0 || type == 3 || type == 5) kept += b.copyOfRange(at, end)
            at = end
            if (header and 0x80 != 0) break
        }
        if (kept.isEmpty()) return null
        kept.forEachIndexed { index, block -> block[0] = ((u8(block, 0) and 0x7f) or if (index == kept.size - 1) 0x80 else 0).toByte() }
        val out = ByteArrayOutputStream(b.size)
        out.add(b, 0, 4)
        for (block in kept) out.write(block)
        out.add(b, at, b.size)
        return out.toByteArray()
    }

    // ---- Matroska and WebM -----------------------------------------------------------------

    private const val SEGMENT = 0x18538067L
    private const val SEEK_HEAD = 0x114d9b74L
    private const val SEEK = 0x4dbbL
    private const val SEEK_ID = 0x53abL
    private const val INFO = 0x1549a966L
    private const val TITLE = 0x7ba9L
    private const val DATE_UTC = 0x4461L
    private const val TAGS = 0x1254c367L
    private const val ATTACHMENTS = 0x1941a469L
    private const val CLUSTER = 0x1f43b675L

    /** What a cluster of unknown size ends at: the next element of the segment's own level. */
    private val SEGMENT_LEVEL = setOf(0x1f43b675L, 0x1c53bb6bL, 0x1254c367L, 0x1941a469L, 0x1043a770L, 0x114d9b74L, 0x1549a966L, 0x1654ae6bL)

    private class Element(val id: Long, val start: Int, val body: Int, val end: Int, val unknown: Boolean)

    private fun element(b: ByteArray, at: Int, limit: Int, clamp: Boolean = false): Element? {
        val idLength = Integer.numberOfLeadingZeros(u8(b, at)) - 23
        if (idLength !in 1..4) return null
        val id = uintbe(b, at, idLength)
        val sizeAt = at + idLength
        val sizeFirst = u8(b, sizeAt)
        val sizeLength = Integer.numberOfLeadingZeros(sizeFirst) - 23
        if (sizeLength !in 1..8) return null
        var size = (sizeFirst and (0xff shr sizeLength)).toLong()
        var unknown = size == (0xff shr sizeLength).toLong()
        for (i in 1 until sizeLength) {
            val value = u8(b, sizeAt + i)
            if (value != 0xff) unknown = false
            size = (size shl 8) or value.toLong()
        }
        val body = sizeAt + sizeLength
        val end: Long = if (unknown) limit.toLong() else if (clamp) minOf(limit.toLong(), body + size) else body + size
        if (end > limit || end < body) return null
        return Element(id, at, body, end.toInt(), unknown)
    }

    /** An element made a Void one of the same length, blanked. */
    private fun voided(b: ByteArray, e: Element) {
        val length = (e.end - e.start).toLong()
        var sizeLength = 1
        while (length - 1 - sizeLength >= (1L shl (7 * sizeLength)) - 1) sizeLength++
        var rest = length - 1 - sizeLength
        fill(b, e.start.toLong(), e.end.toLong())
        b[e.start] = 0xec.toByte()
        for (i in sizeLength - 1 downTo 0) {
            b[e.start + 1 + i] = (rest and 0xff).toByte()
            rest = rest shr 8
        }
        b[e.start + 1] = (u8(b, e.start + 1) or (0x80 shr (sizeLength - 1))).toByte()
    }

    /**
     * A Matroska or WebM file without its tags (title, artist, anything a program wrote),
     * attachments (a cover picture, fonts), title and date; in place, each made a Void
     * element of the same length, and the seek entries that led to them as well.
     */
    private fun matroska(b: ByteArray): ByteArray {
        var at = 0
        while (at < b.size) {
            // (A file cut short still has its segment read as far as it goes.)
            val e = element(b, at, b.size, clamp = true) ?: break
            if (e.id == SEGMENT) segment(b, e)
            if (e.unknown) break
            at = e.end
        }
        return b
    }

    private fun segment(b: ByteArray, s: Element) {
        var at = s.body
        while (at < s.end) {
            val e = element(b, at, s.end) ?: return
            when {
                e.id == TAGS || e.id == ATTACHMENTS -> voided(b, e)
                e.id == INFO -> forChildren(b, e) { child -> if (child.id == TITLE || child.id == DATE_UTC) voided(b, child) }
                e.id == SEEK_HEAD -> forChildren(b, e) { seek ->
                    if (seek.id == SEEK) {
                        forChildren(b, seek) { field ->
                            if (field.id == SEEK_ID) {
                                val target = uintbe(b, field.body, field.end - field.body)
                                if (target == TAGS || target == ATTACHMENTS) voided(b, seek)
                            }
                        }
                    }
                }
                e.unknown && e.id == CLUSTER -> {
                    // To where the next element of the segment begins.
                    var inner = e.body
                    while (true) {
                        val child = element(b, inner, s.end) ?: break
                        if (child.id in SEGMENT_LEVEL || child.unknown) break
                        inner = child.end
                    }
                    at = inner
                    continue
                }
            }
            if (e.unknown) return
            at = e.end
        }
    }

    private fun forChildren(b: ByteArray, parent: Element, each: (Element) -> Unit) {
        var at = parent.body
        while (at < parent.end) {
            val child = element(b, at, parent.end) ?: return
            if (child.unknown) return
            each(child)
            at = child.end
        }
    }
}
