import XCTest

/// Shared audio files and voice messages. Seek in a file, change the speed of a voice
/// message and play a recording sent as Opus in an Ogg file.
final class SoundTests: AppTest {
    /// Five seconds of a tone, Opus in an Ogg file, as another app's encoder wrote it
    /// (ffmpeg with libopus, for voice, at 12 kbit/s): long enough to be paused in.
    private let tone = Data(base64Encoded: "T2dnUwACAAAAAAAAAACkspBKAAAAAF17smQBE09wdXNIZWFkAQE4AYC7AAAAAABPZ2dTAAAAAAAAAAAAAKSykEoBAAAApzlgtAE9T3B1c1RhZ3MMAAAATGF2ZjYyLjMuMTAwAQAAAB0AAABlbmNvZGVyPUxhdmM2Mi4xMS4xMDAgbGlib3B1c09nZ1MAAIC7AAAAAAAApLKQSgIAAAB8lnXuMjUxKCkvMConNC4uJyknIyInHBcRHx0cHR0dHSAhFx0dJyYtLCYnJCUjJiskJRkTEREgSIJbt2xWt/QAAUy21dDZD3fMEhRrI2sg7MA3wAfROINB9KbncCgUzaE+Zc0Ffl6clXLbz7hIpdDhimhfN++3WOaODG9cjyzgFWgVySoE3gS5z8hJU1klThjrnf8kxy6dTxyFVbISSJ1o+XhcjBR5M55tt/7qnvanXdjFqTwwycqDm4OVl/sXuuuD80gxFUidaPl4XIwwysC9mqK2YOk/tihhwUwBDX5GDA63wRe9pFyXw3w/eX0wSJ6xV7wXwCVQRnq6xNBu0qNlkYI5MqIAB/4diddk4bOiBgUWmCqgmAqPVE3OCiBInrFZeFyMEzIIqdSO8SJxJmvwWfxEiG1B++k+N+rZR/knH6TK4JRDYKXb0+zjCahIn/m3vBfAK34A6A5N8RzNqAEZ8aUukzMC4wu9gt+0gTWfXAIPeO/Ry/BIn/m5eFyMFHkr/kZ43ULv/XOB2Bb1/t5Ocgc/+8++9HbJnN/2IHJIn/m5eFyILm6TE5frY2NUiM2BQyCkUeg6/vIizEGl9/kF70TLefaWWdJh+SHd6rcFMQ9uSKFCGXhciC5tsz3FR8KCb9qDuUsQLsySf4l8lYHEN5VDqZJg1w6g1XP945ovjEihQidLfok6QGrwJAj1aJQocEoLL89Z/Ng08GrEl8y3AdulCNZuMSFA6UL3HPpIoUIZeFyB/eU2ol7RdmNamZSwi3KZCvPh8c7FesZMMl/sttzNCOBIoUIZeFyH6i0UG5L1byHMwx/1gp3lfbgHTHVmBPF4D0qA1uwrmSKvSEihQhl4XIgrf86NzueWCVsegep5kV7W3W+fnsmuMvXaBxKOuWmNKkihQhl4XIH+EtvfOJ6JFgAA7X5InDdcLmTjstyg8i/OohvYSJ/5x0t+eSJnLNn7wKhlDsop2+FezL/4aoeZepQGARInWEif+bl4XIH51xtbQrVOm/jIAmFpcCZf9OZiU4cjXgcEWG8ttuT7wEiesWdLfnkiZJMHL/AuG7QCwTfvE/pOM1+HqqhInk0lQuaqHMnO1YmeC7aR031FIZQAgEidMtpjxqoG8snGVYPhHi3wSDdM0dxyhh/xl9Z7qHdhsix60Gq5NC4r3oI/hn9e5Eg3KaHehXDeNB4t2aWvA4bEocg5E7XWkVHjFjSYSDZoRwQ1bvDV3EgA5wGHRL0iqBnNppnUbB9Y4Eg1Eo9k4fLVJv9bEoakdVRHn4B4JOs6zwIqcrk0SDMpz2TiAwnJDxltPF8+KDuvkBfekagC/lx9YfRIMynPZOHRoRW4RTCjJnMYYYI8+/22V/gtZoMDgEgzKc9k4dHMK+Jzf7IjFe5ylChDjzcIOK8uAV62SDMpz2Th4iY3OInx/pSwx0R6fXpjsvDp+UJxR4BWAYxINRKPZOHiFd+LQrNX/z1i8YyDhpp7woe/tEeZC68DR7hIm6MXS922zd3A3Rf3ayzj3NrfGqnMcEibtYQOpo1G4plO2eQKj2dYTjQD2J0EM3qMR+qASJwtw0B2U8j8PNYQWgs8mrxZP6BlHRTNL9bLFYBInKYDQHZTyPxCnIF/QXH61bimoXEDmlD9yOHnuTOZlOV26ARqG6BInWj5eFyCNa64BSV0A3F7hM7REp8jkdyI7NI13Q0q93cm6EeCDEiesVl4XIhamCuH/meJ913DKic3HUkexWT9CDc8TFCWh1go1UnBxrIwGMhWvEifGD5zpk6zsPNHePvtMRVGY30fWOX0vt/+LcIdIXU0q3YpdP6cRRawM06ASKFZXmeCLBobGyDytouFgmeNs0vHaM1uFJdWb0+v6fl/gcHPxSBIoop5eFyMFISW3/TjF/olHgJKjrxxnJURm35gyRH0nlb6Dp8cEAFIoop5eFyMM0nek5dyp/HxEB7gL3za3+Vhqry3pN20ESG+I61Io9LZeFyH7NwhV3CZDRZOQ+w+cDHdA/JJjL+mZFnQz94pCWTiSKPS50t+iIncOJp0d1V4AMAafBD3OwSf2Qgx549goTaZziBIo9LZeFyIWUFMCB40TGEJ1VNMzRLMR4tmrb9+7N37inFE3CpKREij0tl4XIwTIpqNdmBrc7LQhHFNRnzMy1C++4aeDsRfsWxMTk9bX7PLEPZIo9LZeFyILm4FGTZaYdQfJyz3WfqhdV3+QLyKjMdtzotgd8JIpDm+c6ZOECZCP+/M4P69q9ZgsfK7A6Y9RrVVyzrpG8oUK2yASKUbhUi5rLMTFog/frBt3muPcKRc8dFrSUilGzl4XIH+EYnU47TslCknQMRIo9LZeFyH6iwPBYWptC85QEiibC8WuHmuuL8LkqvBK2JYSDwMQd6FbZ8X3GCJAiShUFPzfR5zq3YjK40Cy4gfAPBPZ2dTAAAAdwEAAAAAAKSykEoDAAAAXxu7NDIeHhsaHB8aGh0bHh8fFhghKSsoJykbIiQgJiUjIBoYEg8dGhocGxoZGhwbHx4cHRMcIkg7SucENXDRAITrh7Xhk5C524O9LQMDjZG8pspkQEg6jpHccn6/ySg04atdvbHzaVVaG/tIKlzrhs12gEg5viHccnzvoKdL/a0z6YzWMjSXhMflrpxS0Eg5fbGW1W1g5TA3dvGV0mTrlXEX7UzIc7h3SDgdQdxydvwCtsnLRMW7xONgg07Gcq92+RuOmEg3TNHccnFbHUmfE2abPsBk16s68crTWJGNcuaslOBINwxhltVwlpYUesN6INYchfKOIM7rhnVFhkg2WTHehW7jBwJtuhezDbU6FRDvXcKGsDIgSDUSj2Th8iC38M6FHaL1bL5Xk8bNPVQr/eLXxSNINRKPZOHQGx/aZGYMmiLUApjGpZIxkkUKcEZINRKPZOHSbpxJR7KFTZe4iGx0GBgN0/5SKNKn5DBINTMLqCVn4rC62yvfKLGtMITP88+Wt5hWBnv4fW+ASDabbmK6N2U8XznntnxvjHO83H8UYrXgSirZgo54f0ick5dL3bbMYpN7nYL43q/lk36KWaBInJwXwTpTyPw+dMuxF+/1xYOVbU+8E5RInWkHS36Jvym96mSvfExmqp140GCSNQAK2MhZYIdBceBInrFZeFyCOjU72XoWrK2A4g3uCgaTF5uwBh40A7t5AJv34ewF7QkNgEifGD5zpk6uzMK4ijQlXrvxArO0Ig2Q7pj/1fGqXjzF0kRGY2sYQpEhW3BIoCwXYtTKtlswsNqYykpB5fs5UuywKay9485oDGJEu1kX5D26jziSSKGo/nOmTrOvrPsNlzX6QNLtEQ/kn9Bp1Dh0wWuBsDNjMNkbEdT2SKK812LUyqQYs1E+5a2JjzguvOYNBfz45cu4cB6qJYhjvbW3lGorsUlIo9LZeFyMMzT20K926WQEOfKyN0eObKJ+YyBIo9LZeFyMFHli5Y/lG8nPyDHDctxIvl4nUU2UpB1gUxPASKPS2XhciFc1FVZjQmmXFQEPkmaQ7oJVM7jrhnWMGiDojg3NSKQ5vnOmTgW6RENKqz5UmNxyfW36tzPEFK8lVejpYqBIpRtHS36JQrv5XNapPrPu3AJan946WW9OyZq2/p9Ub9f66jMEsEilGzl4XIgubgQ7x6wnENOmWY8XcoCFRNg7Dvq1jy2DNvUwaIBIpRs5eFyILm4Jsf5/2JzmlmGRVzeiVgtmW+ywX/hpKW9GiEilGzl4XIH6Fiu4r+Ko6t41U1VLoFFFociwnXOyQLIQSKUbOXhciC5tgDf1F75crGGZQTDkIBqGHoBIpPzvFridghSvOVA1Sm4DCxbHcu5X05BIo9LZeFyB+hOjAoJpdH8johhIooqHS356KlZOo+tAkrFIoskdt/Pzlit6NUSk+ThxXyIqJG5kBTI8IM5IMEg6jpHccn2KBBLEJu7vOLUCxE7xxMka2MMgSDp6dwQ1bW4DEtdFT7Hboae6NoxsEY8pL3VIOb4h3HJ9mIIw9gaKPJLcM6VNcU2km+hp3FTqSDjZlwQ1bu1/0Vvwp6CTbYmbwrHY1AOyYhVASDfc0ZbVci7lZFTKdlNQWKfG/jbGZ18SxoBINymh3oVta3QLydl0pBtq5PAKZazSH0UGSDZoRwQ1cICQlU5k/jMPpq+HiFHNe/UDQXBINRKPZOIAuwZdf80hi+GI8AfHj+2UGqgJDM7ASDUSj2Th3nvgJx4E8sSWwvSeSMNyxs5+NiOgSDUSj2Th48yVP39+4abZyPbE0LbiA3EplOohQgEi4Eg1qY8P0aPMOo5bq30TUTavt62Dbb/+oKiD34izn0g2m25iujYs5uSbTa22xURVFuBPZWROgLKRfkhIN1qsgGuur+S2MZrWkyl6qYxJj+luZdHj1aL7QEidaQcBzUY2pOebCF3qNLWNNYBInWkHS36Ju22F2LPXZqGzXmGHoAYJC4nqcOkoSJ3P3nOmTrOtr3b1QKN3nt4vSMHJhv4kiEJ+gtn5Ret7E09nZ1MAAIAyAgAAAAAApLKQSgQAAAAch0YoMiclKSkgJCAiKiIaGiIeHBAPGBwbGBobGRscGx4dHhMZGiUoJyMlKSYmKhsgJBcbIRMUSJ6xZ0t+ib8o1EJZRrjbP0TxjrciqcMmjWwg6HBp4FfpkAczQTwhSKFCGXhcgjpcTEQ4cRKEqp1rcn/fN+bNwSaHRjAYtmT7+O9agEihQhl4XIwUaI+OT7dkCDZtTnsQAZ5JhmBPVvh8CIJLwFMJiZwhqScaSKF0dS/GTrNLaHxn9vdTyyinMtfChcwHBfLvlvWBDFSaQ63IGaw6V9BIo9LZeFyMMzU3Yj/snPgGqO13f5+2OIiu8yYyVGxjwEij0udLfok6QeHrKoXuEKLm6fhrlzD6xClD1WUB1jqtwzehQEij6h5ngi0THWL1ZCNohNnzq1bczGxX3YMdacJyAQ4oSKUbOXhcjBRoLadoWBmTLJo3DZt5VHgbaNLkT6uQEwN6VUilG0dLfnrQmKXZ8DLE53ZBsdNUWr5vhxmwXX3yFPRECxdlACqYvj7JGEilgh5zpk4QIUYcj86XlhTJ04ueMD38Az1+Ox99b6G/tIBIpmPlSLmlctQ7AnTGlDsx9DOFS+0Ej4QumEimY5l4XIhZQTfcZK09elA0JCBZEwWWfTusSKUbOXhciC5uCagfNjUAomjXMBCq+FKC6hGEbId/7z83kEilGzl4XIgrgEwMk8qopYkiHoP9ftPpCRBkwy1hQEilGzl4XIguTitYQISNHlA7PkrJyIa4W7kWdZdIo7SPFrifDB7SsmhHLHIQSKKKh0t+Yis5ee3HIJMbSKKLTAm0H/QBsXb8UdVWaNzeY6cH/CZ4SDm+Idxydl+HKL0hMCRmzx0iZJhACPs0Olg3O0g5mvHehW1RY+E+wqglnjbGDBg82ZqglIuloEg42ZcENW1C8DS9LAGaGh27FIAVY3uyFUg3+hHehXCKVmAgM6YddtBBPUmNtRfDgp6ASDc4twQ1bu0hSk/CPLLaAyT/d+bk+DBOcd62SDZ8YdxyhFyrRksWLn0INoK33P2hTxDtJ0g1Eo9k4gBpiPgtKKo6OU3ND2IkqTS5D8IvIEg1Eo9k4c8eRwlmibsyvP2673fbQKDKzGTGOuBINRKPZOHO3ZTQPdP1TCJIwad/QFWYQR5EUPVINRKPZOHh7nbIMV3MchACBFsK2tRtIZjTWRYuUsBINVtdUBGb8lQDzXUaN5M++R7wP6aTlJ5N3yw2ykg2vMdd6jmq0uVQmjR83DP0EokGUFBBKZwrKJdHoEick61m988D6naYOkeQEjN5jRxInKYDQHZTyPw8o2saeQ3hAQOwAMZOeR20SJ2APmeCLbAxrjSTc+x/IA/A4t0Gp8qE8fBInrFnS356yHClJXJrQROWOg3JseNjctiuSRP0tq+9W659qWDMSJ/5uXhcgjpbolJh9UHkywcJKNQNyMuvbXClY3fkdTMx3mLhRMMiGUigLBdi1Mq3TOffFAQtm1lEQ8eOnc6ydUPQTO1oxCsTCuK8qAxThUiiinl4XII4jjvXqQsfAY8UeLQOIIppaU1lcDXIDBmhYikeSKKKeXhci+OCB/TrCGUjY7OTWScl5+xofrTmtHO5HF3fb0v0gUiiiodLfom7bvFMcw5szn7jCDgLPTSlffKITINkDSh098KSuNM6RWUQSKQ5vnOmThAmMFuZJu4yhBAjHdJpid19E8EoDyBEfGH2mXp5sehIpRs5eFyMFHkwK6tdj0wzdHbgH1hBzdFiPON/USUQ8xWKPc6MPEilGzl4XIhZQUdT41pKEeSMwV0Rsz4fBTteWYj67dED1+iJ2R2ET3B3gEilGzl4XIvjW4HoiQdH/ZRVBb2Yb0yzZs4NQEilGzl4XIH6E9E7sc64xMIFLs2RtEyWmrDeUkmuuOJhSKUbOXhciC5udDDI0tOwnftiUoGDN55hHqyQ1fZkB/0XC9mmSKUbhUi5rGe7QQMdfsO3ltHjBevLKtVIpRs5eFyIK4DhFnD3eRj1xKhjEec/xqWjbPlIpRs5eFyH6i3U6FLkiCAoEXfJ9BU1rlM6HZsHa/0qWaBIpLcXEQifHdYu5IXv3xEZNOpQSKKKeXhch+os5prkQyR9ZPZ+b0BPZ2dTAAAA7gIAAAAAAKSykEoFAAAAvsWmWDIcGxsaGx0dGxweHRkdHxMcHh0oIykrJCsfHBshHh0YGRgQHB0dHB4bHhsbGh0fIBMaG0iii0wJtB/0AhGYF9aOpcjZdRj+cjH62ztGZQRIOo6R3HJwFYElwk3XXuyNUTTIICumOnJDwQtIOmth3oVu65hinsTVuKvhbcSv8JnLnDK0uZRIOX2xltVtR94HmyhoVINNDk4GMUgQ+7fVWUg4CScENXJCZu3x4cNW4KB+2TMzUTZHSKI+9Eg3OLcENW1qpsGa0lis8oArln6bIb6JZOIJxHpASDZ8YdxyfvWEsg2INrpvKD+gxB0RzMLS7zq9z3lINRKPZOHfMKIPW8w31IsYodBcTP8QHJ4PeEBINRKPZOIAdtAvdTAGG+ntdHai5pO5i5St02PASDUSj2TiAxVv746RGAOpQ6SEhr7SMUdc1/o6U8VASDUSj2Th0waD1dRdbGm7+ddysxxrIp5ihYxpVvBINamPD9GgxkwQcN069cL6yHbMr2apRdWxSDa8x13qN2F0NQQ6RfOAHNsy2iE2dCtJGdmav+BIN2veYro5l9v39eiPp0U4NE0amgVPTrom7Vc9ymlRSJ1pBwHNR6Q6JPgIjSE905SHYEidaQdLfoiJ20TnSuW3B/HSVnUvz6kn4zV0UNRInrFZeFyCOluW+40S7UYISQW9bnSQwFDYCtx2BBJInxg+c6ZOrshTGL5VGpsJAwfgCMezwEnQlccIBEif+cdLfnrQmpU6+RN7PAz6Jcy0U6zgQT8ip9/Tlhy+wQ7niKeoqeBIoaj+c6ZOs63CEwNQUJALkqQ/AMH1ZVYpDtkb2ifDFSA0QEiiiodLfom/KNbzAD8ebuDTUeiDsOp65NBje1ojNXc+Ii9JbisGq5FQSKKhvmeCLRN5CVAYrT2G8mVobKR9LHfzpt4O3P7+oYZUwCL18rEQOPzL1kij0tl4XIwUhBjIoxF4MDVCquoJqEytR7+Xew50Dz+doi0pckij0udLfnrQmMVYcooIRvNAcR4UtxqkGkxmrC2b7b5vebz4w9ldDmsHhAxIpYIec6ZNBYImIkfy59EjYAW8kxqmJapd7qz0QrsaSKZjmXhci+GgWBn5Qtp93zBFO5nNX58V35NagEimY5l4XII4eYJP1pVKMLm6K6nwvpTrSFjStEimY5l4XIfqWplN0kanZIkhDPtya8kK70pmAzB5JIgVQEil/2VC5quP3dXlro7ZefjCTGG6RME/OJ8iati54EilGzl4XIgubYk9MIQ+KXACz13ElYCpRxW4PhsgSKT87xa4nYINh4IESY+DpKjGH1ULFOoQSKPS2XhciCt/s/zJDbRRL8HaLrcleO9DEEiiinl4XIfqWUipnW9vwuWFceaR74+3bEiiJlcRCJ8MIjnh5/aISkBIoQwr2SiN2Jb0zEQ4d9I2mZM4qNncR7E1p1+gSDjtsdxycZk4jX66oDGMZpBMLlPU2urcxDFWXzBIOO2x3HJwx339FwRCfeZydeUMo6NYqv2fSxsmBUg4HUHccnZ84qn5OOiWvbggTvsKDKNvmFCU+OpIN9zRltVvY/Jx72qeitwZPKWu2p2VlotbZ+jjYSBINnxh3HJv7Wy034uiRcL35kJKvCP6rdSVfRBINjvxltVtmG9aJnW4xhY9NZ3pRsQQt8vnWmrrJVBINRKPZOIAyBu3G3MbNEfIzG7SIU6evn+XSYBINRKPZOHfH1gX00/N7xg2xUvfbZ7o4O7hEsxINRKPZOH/srm1IGuLRl/NdsFcri89bRspsEg1MwuoJWAEsnzwigoDcstMd5TKf1D3OvCAgfZwSDZ8YdxycRH4JAzcIPaoJCwM33TBZL0lSecB960IkEg3WqyAa67gET8EySJjtklqdKw/2SMH+EwPpXP7n7JgSJ1pBwHNR6Q7QshYdMb9GAwtgEidaQdLfom1fSYuxWx8pVde6+TclLOzNuvASJ3P3nOmTrOw7LBx2Vm/xQ/VV5iIBxZj4fZuT2dnUwAAgKkDAAAAAACkspBKBgAAACzf8agyHiUkHSAmHyEgJR8lHCQdEhYgHB0bHRocGR4ZGx0hHxIZHR8lJSMjGyUjJCAhHSUdIxRInrFnS36Jvym/lj7Cxl2NiJRKXCF/htWAfZQuL9FIoBD+Z4IsGmfgvTqepArVfPviUVJ+tNfweof9rUPpwZAX6wtASKFCGXhcjBRo377L1HDZ42alZu6huuy8WfaJazqJ+nU18MCQSKF0d2LUyrdNF3KlCbGS+3U5kBNXzL4K7Zv4qUtIoqG+Z4ItsDOsTDMGlxByP6rSVVp2/X641tErelZackij0udLfolH3Usr7bXVSgEwuQfNWTxynnhBNhWSJKTOZVV+HxDgSKPS2XhciFlQPxBeEm5+oW1H2rpx5Fc6g7xX/azhgEij0tl4XIgwRObWLXUBb1rEcVHnyaHSfK9TkQQwLm9h4Eij0tl4XIwwy2VAyOFH0EzrIounw0+92p6/xCXitKjQSKPS2XhciC5OSy3uYlaCDiXeZr/Vk7S5wvLbZSz5jzF1UvL4VEij0tl4XIgubnwEzuzKZGYo92H37E2vxgcpD336PlhIo9LZeFyB/hJDtpHj3sDgtPGEsIie+E4+c0e9C6Wz5Pk04ihhSKPS2Xhch+pZ3ZoLRrFO3viwqOAqxFB6TS5QIEij0udLfnoqVQcRfVJ+TqjPhMA+3hYlGSjhIXK5aCX9bsRIFEij0tl4XIfqWnnC+tgvfB7FoN00mFksDj4FbYgoSKKKxUi5pXL7kjHDeMA4TqMISKFCGXhcgfoVR6k50RBerFNFzyF2xEihQuwJtB/0CB5kCZd8/KrRphWR9Q3sSep7mVAs/j2oSDm+IdxydoqQbVRvohuPDxdEYrSa3gPzUsxEwEg5mvHehXJAwxgG36FqjR0Fn7I4mALboiHTR65ASDitQZbVbUL36s1MtaDOmiudMmkfe0+ibmWASDfc0ZbVbUHxwKjBLgwzTGdTMTQx7T6313mX3sBINymh3oVu3xzgNQPQX2xIPdIM5whupwflXEg2aEcENXIshlHJ2fURGsdO/rsdubu6P1Jg/6hINRKPZOHPWbwFe1Zoi5YPuaPEr9AUxpiASDUSj2Th0vzA+68pytumfAdde2XJfRd/fwJhZ0MgSDUSj2Th4E3Xr0ZVxGchZxo6awWqV72x7Ug1Eo9k4d8iFkqrau/CGdeZv4f4M5h5jg7otkg1W11QEaO1szzOiuQBYtehOOa9psJFPd47X2OkSDaKPIBrruiraIYdHZQVzKiOmdRXSR5SFiIy7TqgiLCASDdr3mK6NlQvKxlY1v00Wjch1YUklGn74ysCoGupMEidaQcBzUef010I/vSbAXsGWkidgD5ngi2wNPaatlAXSjTftFmI90HQqyhInrFZeFyMM0mctrC+/+0JEnaH2jpcMpUpcyDdgEif+bl4XIwzNTjGCinRkWT6xwXGc7RzMlOOySWQ+ThIoCwXYtTKosvFyHobi6gLDslr9/IvIrzBPV0CjWzMj68roSnYSKFZXmeCLRN7eb3hJ5ozGSrzaoVZjgMkszfCLvbhRv66xvAiQEiiinl4XIwzSb7p39hLXJ6MBknysUn/xYPscSN6E6KDosxgSKKKh0t+ibtuK4Kcqpjyp2CQEcSHEa8POdCYdo1kQnlWTIBIo9LZeFyIWphezPBeT3bXpz14NCer744whCZIo9LnS36Ju22i5/uDn4Ugas+ncv8OJjxCd+UChEezHAf0lIb0SKPS2XhciFc0vinM4/G626mXx4Dk6PLH0+j7DbQu5e7l1/hIo9LZeFyIMEVDLEiYii19e+zUheuHscbyPK5yPXF/Zb6K+YBIo9LZeFyB+jvVGOEZegmUBnpXSQFo3WudW/gP4H/XwEikOb5zpk4FTSsrLfACPqPBnmtBEwZPJ/LD0UBoKNTpwEik/OCHw9SxgZgG0sMS5qG9vts91H2vbxpnZF0wSKPS2XhciC5ueCSEkm7jtI9iULX5cpo9JVwhr0PDpCLrgVVetEij0tl4XIgubYBSuUDwwJmfkIr8kw8MW/b12pGASKNupULmq5CNs/0N0rwBfXVSkkg+cM3PPIdF7dR1a+w3bIBIoop5eFyH6izkw2rtd0VyT+KHgE9nZ1MABLiqAwAAAAAApLKQSgcAAADO79fRARFIBjBmg1MnFH1Hk9i6kX6kEA==")!

    /// What the app told of how its sounds began and of iOS's warnings (PerformanceTold.swift),
    /// kept with the test's result once the app has read its log twice more; and that iOS did
    /// not warn of the screen's thread waiting, for the audio session or anything else.
    private func toldOfSounds(_ what: String) async throws {
        let told = element("performance-told")
        XCTAssertTrue(told.waitForExistence(timeout: 10), "what the app tells of its sounds")
        let checked = { Int(told.label.split(separator: ";").first?.split(separator: "=").last ?? "") ?? 0 }
        let before = checked()
        // (On a busy Mac iOS takes long to hand its log over.)
        try await eventually("the app's log read twice more", seconds: 120) { checked() >= before + 2 }
        XCTContext.runActivity(named: "\(what): \(told.label)") { _ in }
        XCTAssertTrue(told.label.contains("hang-risk=0;"), "iOS warned of a wait on the screen's thread: \(told.label)")
    }

    /// Waits until the element says `label`.
    private func wait(_ element: XCUIElement, says label: String, _ what: String, timeout: TimeInterval = 20) {
        let said = XCTNSPredicateExpectation(predicate: NSPredicate(format: "label == %@", label), object: element)
        XCTAssertEqual(XCTWaiter().wait(for: [said], timeout: timeout), .completed, "\(what): it says \"\(element.label)\"")
    }

    func testSeekingWhilePausedAndPlayingInASharedAudioFileWithoutDuration() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "lyra\(run)"
        let lyra = try await lab.register(me, "lyra-secret-1", signedIn: true)
        let room = "Music \(run)"
        let roomId = try await lyra.createRoom(named: room, invite: [])
        // A WAV header for twenty seconds of 16-bit mono at 8 kHz, followed by silence.
        // No duration in the message: only the player can know it.
        let header = try XCTUnwrap(Data(base64Encoded: "UklGRiTiBABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQDiBAA="))
        let wave = header + Data(repeating: 0, count: 20 * 8000 * 2)
        try await lyra.sendFile(wave, named: "Quiet.wav", mime: "audio/wav", as: "m.audio", to: roomId)

        app.launchArguments += ["--tell-performance"]
        signIn(lab, me, "lyra-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room")
        let play = app.buttons["sound-play"]
        tap(row, until: play, "the shared audio file")
        let slider = app.sliders["sound-position"]
        let time = element("sound-time")
        XCTAssertTrue(app.staticTexts["Quiet.wav"].exists)
        XCTAssertFalse(element("voice-bars").exists)
        XCTAssertFalse(app.buttons["voice-speed"].exists)
        XCTAssertEqual(time.label, "0:00 / –:––")
        XCTAssertEqual(slider.label, "Playback position")
        XCTAssertFalse(slider.isEnabled)

        play.tap()
        wait(play, says: "Pause", "playing")
        XCTAssertTrue(slider.isEnabled)
        try await eventually("the elapsed time advances and the player knows the length") {
            time.label.hasSuffix(" / 0:20") && !time.label.hasPrefix("0:00")
        }
        play.tap()
        wait(play, says: "Play", "paused")
        XCTAssertTrue(slider.isEnabled)
        let middle = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        middle.tap()
        try await eventually("a tap halfway through the file") {
            ["0:09 / 0:20", "0:10 / 0:20"].contains(time.label)
        }
        XCTAssertEqual(play.label, "Play", "seeking did not start playback")
        shot("audio-file-paused")
        middle.press(forDuration: 0.5, thenDragTo: slider.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.5)))
        try await eventually("dragging back towards the beginning") {
            let elapsed = time.label
            return (2...6).contains { elapsed == "0:0\($0) / 0:20" }
        }
        XCTAssertEqual(play.label, "Play", "still paused")

        play.tap()
        wait(play, says: "Pause", "playing on")
        slider.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5)).tap()
        wait(play, says: "Play", "jumped ahead to the last few seconds and finished", timeout: 9)
        XCTAssertEqual(time.label, "0:00 / 0:20", "ready to play again from the beginning")
        XCTAssertTrue(slider.isEnabled, "still available for seeking")
        try await toldOfSounds("a shared audio file played three times")
    }

    func testAVoiceMessageIsPlayedPausedAndPlayedAtAnotherSpeed() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "xan\(run)"
        // Xan through the API as well: a room, and a voice message in it from another device.
        let xan = try await lab.register(me, "xan-secret-1", signedIn: true)
        let room = "Wheel \(run)"
        let roomId = try await xan.createRoom(named: room, invite: [])
        try await xan.sendVoice(tone, millis: 5000, loudness: (0..<40).map { 200 + $0 * 20 }, to: roomId)

        app.launchArguments += ["--tell-performance"]
        signIn(lab, me, "xan-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room")
        // In the list of rooms it is named plainly, as a call is ("[Voice message]" before).
        try await eventually("the voice message in the list") { row.label.contains("You: Voice message") }
        XCTAssertFalse(row.label.contains("[Voice message]"), row.label)
        let play = app.buttons["sound-play"]
        tap(row, until: play, "the voice message")
        // What it is, said to who cannot see it: a voice message, of five seconds.
        XCTAssertEqual(play.label, "Play")
        XCTAssertEqual(element("voice-bars").label, "Voice message, 0:05")
        XCTAssertEqual(element("sound-time").label, "0:05")
        shot("voice-message")

        // The speeds, one touch after another, and around; at half speed it lasts ten seconds.
        let speed = app.buttons["voice-speed"]
        XCTAssertEqual(speed.label, "Playback speed: 1×")
        for next in ["1.5×", "2×", "0.5×"] {
            speed.tap()
            wait(speed, says: "Playback speed: \(next)", "the speed after a touch")
        }

        // Played: the button pauses it. Paused, it waits where it was; played on, it ends,
        // and the button plays it again.
        play.tap()
        wait(play, says: "Pause", "playing")
        XCTAssertFalse(element("sound-problem").exists, "nothing went wrong with it")
        play.tap()
        wait(play, says: "Play", "paused")
        // Where it stopped is shown in place of its length: somewhere before its end.
        let stopped = element("sound-time").label
        XCTAssertTrue(["0:00", "0:01", "0:02", "0:03", "0:04"].contains(stopped), "paused at \(stopped)")
        play.tap()
        wait(play, says: "Pause", "playing on")
        wait(play, says: "Play", "at its end", timeout: 40)
        try await toldOfSounds("a voice message played twice")

        // The speed is kept for the next one, and over a new start of the app (which comes
        // back to the conversation that was open).
        app.terminate()
        app.launchArguments = []
        app.launch()
        XCTAssertTrue(speed.waitForExistence(timeout: 60), "the voice message again, after a restart")
        XCTAssertEqual(speed.label, "Playback speed: 0.5×")
    }

    /// A voice message recorded here is not lost by leaving the conversation, while it is
    /// recorded or after, by the app going out of sight or by a new start of the app; and
    /// nothing leaves the device until it is sent. At a large size of text.
    func testARecordedVoiceMessageWaitsAndStaysOnTheDevice() async throws {
        guard let proxy = labProxy() else { throw XCTSkip("no lab proxy: run the tests through scripts/ios.sh test") }
        let lab = try Lab()
        let run = Lab.run
        let me = "yael\(run)"
        let yael = try await lab.register(me, "yael-secret-1", signedIn: true)
        let room = "Clay \(run)"
        let roomId = try await yael.createRoom(named: room, invite: [])
        try await yael.send("Listen first.", to: roomId)
        app.launchArguments += ["--no-microphone", "-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityL"]
        signIn(Lab(through: proxy), me, "yael-secret-1")
        let row = app.buttons["room \(room)"]
        let record = app.buttons["record"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room")
        tap(row, until: record, "the conversation")
        // (Other tests may be uploading through the same proxy at the same time.)
        let requests = try await askProxy(proxy, "POST", "/_proxy/log", [
            "response": NSRegularExpression.escapedPattern(for: roomId),
        ]) as? [[String: Any]]
        let tokens = Set((requests ?? []).compactMap { $0["token"] as? String }.filter { !$0.isEmpty })
        let token = try XCTUnwrap(tokens.count == 1 ? tokens.first : nil, "one session saw this room")

        let recording = element("recording")
        let stop = app.buttons["record-stop"]
        let play = app.buttons["record-play"]
        let remove = app.buttons["record-delete"]
        let send = app.buttons["record-send"]
        func begin() async throws {
            record.tap()
            let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"].firstMatch
            try await eventually("recording, or iOS's question") { recording.exists || allow.exists }
            if allow.exists { allow.tap() }
            XCTAssertTrue(recording.waitForExistence(timeout: 20), "recording")
            try await Task.sleep(for: .seconds(3))
        }
        func delete() {
            remove.tap()
            XCTAssertTrue(record.waitForExistence(timeout: 10), "the box again")
            XCTAssertFalse(play.exists || send.exists, "deleted")
        }
        func leaveAndComeBack() {
            app.navigationBars.buttons.element(boundBy: 0).tap()
            XCTAssertTrue(row.waitForExistence(timeout: 20), "the list")
            tap(row, until: play, "the recording, waiting in its conversation")
        }

        // The second of two quick touches on Stop does not send. All of it within reach.
        try await begin()
        stop.doubleTap()
        XCTAssertTrue(play.waitForExistence(timeout: 10), "the recording, to be listened to")
        try await eventually("all three buttons within reach at large text") {
            play.isHittable && remove.isHittable && send.isHittable && send.isEnabled
        }
        shot("voice-preview-large")
        // Left while it plays, it is there on return, and plays again.
        play.tap()
        wait(play, says: "Pause voice message", "playing")
        leaveAndComeBack()
        wait(play, says: "Play voice message", "silent since")
        // Over a new start of the app too, which comes back to this conversation; its sound
        // is kept with it.
        app.terminate()
        // (In dark, for its picture.)
        app.launchArguments.removeAll { $0 == "--forget-everything" }
        app.launchArguments += ["-brightness", "dark"]
        app.launch()
        XCTAssertTrue(play.waitForExistence(timeout: 60), "the recording, after a new start")
        shot("voice-preview-dark")
        play.tap()
        wait(play, says: "Pause voice message", "playing after a new start")
        delete()

        // Left while it is recorded: what was said until then waits.
        try await begin()
        app.navigationBars.buttons.element(boundBy: 0).tap()
        XCTAssertTrue(row.waitForExistence(timeout: 20), "the list")
        tap(row, until: play, "what was said until then")
        delete()

        // The app out of sight ends the recording, and keeps it.
        try await begin()
        XCUIDevice.shared.press(.home)
        app.activate()
        XCTAssertTrue(play.waitForExistence(timeout: 20), "what was said before the app went")
        delete()

        let uploads = try await askProxy(proxy, "POST", "/_proxy/log", [
            "token": token, "path": "/media/(?:[^/?]+/)?upload(?:[/?]|$)",
        ]) as? [Any]
        XCTAssertEqual(uploads?.count, 0, "no upload, even one without a message")
        let events = try await yael.events(in: roomId)
        XCTAssertFalse(events.contains { ($0["content"] as? [String: Any])?["msgtype"] as? String == "m.audio" }, "nothing sent")
    }

    func testAVoiceMessageIsRecordedThrownAwayOrSent() async throws {
        let lab = try Lab()
        let run = Lab.run
        let me = "yara\(run)"
        let yara = try await lab.register(me, "yara-secret-1", signedIn: true)
        let room = "Slip \(run)"
        let roomId = try await yara.createRoom(named: room, invite: [])
        try await yara.send("Say it out loud.", to: roomId)

        // (The simulator is on a Mac that has no microphone at all, and iOS then records
        // nothing: the app stands in for it with a tone, written as iOS writes a recording.)
        app.launchArguments += ["--no-microphone", "--tell-performance"]
        signIn(lab, me, "yara-secret-1")
        let row = app.buttons["room \(room)"]
        XCTAssertTrue(row.waitForExistence(timeout: 60), "the room")
        // With nothing written the button records; with something written it sends.
        let record = app.buttons["record"]
        tap(row, until: record, "the button that records")
        XCTAssertEqual(record.label, "Record a voice message")
        XCTAssertFalse(app.buttons["send"].exists, "no button to send nothing with")

        // iOS asks, the first time, whether the app may hear the microphone: it may.
        record.tap()
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Allow"].firstMatch
        if allow.waitForExistence(timeout: 8) { allow.tap() }
        let recording = element("recording")
        XCTAssertTrue(recording.waitForExistence(timeout: 20), "the recording, in place of the box: \(app.staticTexts.allElementsBoundByIndex.map(\.label))")
        XCTAssertFalse(element("composer").exists, "no box to write in while recording")
        let stop = app.buttons["record-stop"]
        let send = app.buttons["record-send"]
        XCTAssertEqual(stop.label, "Stop recording")
        XCTAssertFalse(send.exists, "nothing goes without being there to listen to first")
        shot("recording")
        // Thrown away: the box is back, and nothing was sent.
        app.buttons["record-cancel"].tap()
        XCTAssertTrue(record.waitForExistence(timeout: 10), "the box again")

        // Recorded again, long enough to be paused in, and listened to before it goes.
        record.tap()
        XCTAssertTrue(recording.waitForExistence(timeout: 20), "recording again")
        wait(recording, says: "Recording 0:04", "four seconds of it")
        stop.tap()
        let preview = app.buttons["record-play"]
        XCTAssertTrue(preview.waitForExistence(timeout: 10), "the recording, to be listened to")
        XCTAssertEqual(preview.label, "Play voice message")
        XCTAssertFalse(recording.exists || stop.exists || element("composer").exists, "in the box's place")
        XCTAssertEqual(send.label, "Send recording")
        try await eventually("the way to send it") { send.isEnabled }
        shot("voice-preview")
        preview.tap()
        wait(preview, says: "Pause voice message", "playing before it is sent")
        preview.tap()
        wait(preview, says: "Play voice message", "paused")
        XCTAssertFalse(app.buttons["sound-play"].exists, "no message yet")
        let before = try await yara.events(in: roomId)
        XCTAssertFalse(before.contains { ($0["content"] as? [String: Any])?["msgtype"] as? String == "m.audio" }, "nothing sent yet")
        send.tap()
        XCTAssertTrue(record.waitForExistence(timeout: 10), "the box again, once sent")

        // What went out is a voice message as other apps send them: Opus in an Ogg file,
        // said to be one, with its length and its loudness.
        var sent: [String: Any]?
        try await eventually("the voice message at the server") {
            sent = try await yara.events(in: roomId).compactMap { $0["content"] as? [String: Any] }
                .first { $0["msgtype"] as? String == "m.audio" }
            return sent != nil
        }
        let content = try XCTUnwrap(sent)
        let info = try XCTUnwrap(content["info"] as? [String: Any])
        XCTAssertNotNil(content["org.matrix.msc3245.voice"], "said to be a voice message")
        XCTAssertEqual(info["mimetype"] as? String, "audio/ogg")
        let millis = try XCTUnwrap(info["duration"] as? Int)
        XCTAssertTrue((3900...8000).contains(millis), "\(millis) ms")
        let audio = try XCTUnwrap(content["org.matrix.msc1767.audio"] as? [String: Any])
        XCTAssertFalse((audio["waveform"] as? [Any] ?? []).isEmpty, "its loudness over time")
        XCTAssertNil(content["file"], "the room is not encrypted: the sound is where it says")
        let sound = try await yara.media(try XCTUnwrap(content["url"] as? String))
        XCTAssertEqual(String(decoding: sound.prefix(4), as: UTF8.self), "OggS")
        XCTAssertNotNil(sound.range(of: Data("OpusHead".utf8)), "Opus in it")
        XCTAssertNotNil(sound.range(of: Data("OpusTags".utf8)))

        // And it plays here, as any voice message: read by iOS's own reader.
        let play = app.buttons["sound-play"]
        XCTAssertTrue(play.waitForExistence(timeout: 30), "the voice message, in the conversation")
        play.tap()
        wait(play, says: "Pause", "playing what was recorded")
        XCTAssertFalse(element("sound-problem").exists, "nothing went wrong with it")
        wait(play, says: "Play", "at its end")
        try await toldOfSounds("two recordings and one played")
    }
}
