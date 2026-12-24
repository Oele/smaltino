Films for the tests of what a video is sent as, made with ffmpeg's own test picture and sound:

- `hdr.mp4`: a second of 1920 by 1080 in HDR (HEVC, ten bits, BT.2020 with HLG), with AAC sound,
  as the cameras of many devices film.
- `hdr-av1.mp4`: the same in AV1, for Android's emulator, whose decoders read no HEVC of ten bits.
- `hevc.mp4`: a second of 640 by 360 in HEVC, eight bits, without sound.

    ffmpeg -f lavfi -i testsrc2=size=1920x1080:rate=30:duration=1 -f lavfi -i sine=frequency=440:duration=1 \
        -vf format=yuv420p10le -c:v libx265 -tag:v hvc1 -crf 40 -profile:v main10 \
        -x265-params colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited \
        -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -c:a aac -b:a 32k -movflags +faststart hdr.mp4
    ffmpeg -f lavfi -i testsrc2=size=1920x1080:rate=30:duration=1 -f lavfi -i sine=frequency=440:duration=1 \
        -vf format=yuv420p10le -c:v libsvtav1 -crf 50 -preset 8 \
        -svtav1-params color-primaries=9:transfer-characteristics=18:matrix-coefficients=9:color-range=0 \
        -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -c:a aac -b:a 32k -movflags +faststart hdr-av1.mp4
    ffmpeg -f lavfi -i testsrc2=size=640x360:rate=30:duration=1 -c:v libx265 -tag:v hvc1 -pix_fmt yuv420p \
        -crf 40 -movflags +faststart hevc.mp4
