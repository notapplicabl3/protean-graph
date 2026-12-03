# Fonts in the binary (intake record)

`crates/app/src/theme.rs` embeds these six files with `include_bytes!` and registers them at launch (`AppSpec::fonts`). Inter carries prose and controls. Geist Mono carries compact labels and machine values. Both families have the SIL Open Font License 1.1; the licence texts are beside the files.

The files are copies of the pinned set of the earlier Swift app (added there on 2026-10-12). They entered this repo on 2026-11-09. Fonts are data: no install script ran.

| Family | Release | Archive sha256 | Files |
|---|---|---|---|
| Inter | 4.1, 2024-11-16, https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip | 9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e | Inter-Regular, Inter-Medium, Inter-SemiBold, InterDisplay-SemiBold (from `extras/ttf/`) |
| Geist Mono | 1.7.2, 2026-06-01, https://github.com/vercel/geist-font/releases/download/v1.7.2/geist-font-v1.7.2.zip | 7fc800d2ac6b92844895196e5041aca55d814c15db70c44f79b3b83ab82b04e2 | GeistMono-Regular, GeistMono-Medium (from `GeistMono/ttf/`) |

File hashes (`shasum -a 256`):

    90b15711dc3779b2e64e8aff5228154dd019a90bce4947549c4a8a8a43f2ac25  GeistMono-Medium.ttf
    42d8ad2e610238e64e8abfcde3037c63f7850a73928742b7ab7229d897bcb155  GeistMono-Regular.ttf
    97ad806f526e41546d46365bb3a393145f75b7b1568913db74549ad8b8dba872  Inter-Medium.ttf
    40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82  Inter-Regular.ttf
    78a843fade9d4612a5567302fb595b56976eb5fcebf4fea5a5912d638bafcde3  Inter-SemiBold.ttf
    0310d7a325896129730c6c8cf9a6e0f81ee258bedf77b1ff059b2a7b75f74e02  InterDisplay-SemiBold.ttf

To update: download the release archive, check its sha256 against the table, copy the same files, and replace the hashes. The family names for `theme::FAMILIES` are "Inter" and "Geist Mono"; the wordmark names "Inter Display".

## The math fonts (`katex/`)

`crates/app/src/math/fonts.rs` embeds these 20 files with `include_bytes!`. The math engine (RaTeX, without its `embed-fonts` feature) reads its fonts from a folder at run time, so at the first formula of a launch the app writes the embedded bytes to one folder in the system's temporary folder, and the engine reads them from there once. No math font is fetched, and no system font is read for math. They are not registered as text fonts.

The files are the `fonts/` folder of the crate `ratex-katex-fonts` 0.1.15 (2026-10-16), the version of the engine's other crates. They came into this repo on 2026-11-19 from the archive that the spike's intake checked. The fonts are KaTeX's, under the SIL Open Font License 1.1 (`katex/OFL.txt`, `katex/FONT_NOTICE.txt`). Fonts are data: no install script ran.

| Crate | Release | Archive sha256 | Files |
|---|---|---|---|
| ratex-katex-fonts | 0.1.15, 2026-10-16, https://static.crates.io/crates/ratex-katex-fonts/ratex-katex-fonts-0.1.15.crate | 729e7ad006c577bdf21d0fe11cf93889b816c06195dddc0dfa4d94cd2d894799 | the 20 `KaTeX_*.ttf` files of `fonts/`, with `OFL.txt` and `FONT_NOTICE.txt` |

File hashes (`shasum -a 256`, in `katex/`):

    68534840bcfdd2bffb6f0e8deb48684dd01e7f04ea2813267577afb906de1d13  KaTeX_AMS-Regular.ttf
    07d8e303ce4fc12b4bb54f1004170dd190a1f3db45d400fe68060df3e0897268  KaTeX_Caligraphic-Bold.ttf
    ed0b74372feefcbb9c0666b2e210da37b7e49fa7fbbf3eeb11db5f693dacfbb7  KaTeX_Caligraphic-Regular.ttf
    9163df9c7122432e6495b4229fa9071cf9ae86a758ae5efc4924ec2e1a6dbce1  KaTeX_Fraktur-Bold.ttf
    1e6f9579e90e2cac37f8f60a597c436e075c114385652b7cbeb0dec0421291b3  KaTeX_Fraktur-Regular.ttf
    138ac28d1663b3037e9c5f52371fa5c63d8324f4a38d22cd573e6ea3a3fd0cf8  KaTeX_Main-Bold.ttf
    70ee1f64a20f2048c21940ef46d0144fd215baa953ca69afd1e31e98544f708f  KaTeX_Main-BoldItalic.ttf
    0d85ae7cc30f23790a7f1a58c4a112fdca8aae769b6ba11429af1d98b1b6cb3a  KaTeX_Main-Italic.ttf
    d0332f52868370fd83ae7fa46470f90c8f2eab2fcf12bc4f88080b340c95a830  KaTeX_Main-Regular.ttf
    f9377ab0271cda59af24bcffbd46a4d0c8a3572ffafdbb38de2ad5ea7b0d5ee5  KaTeX_Math-BoldItalic.ttf
    08ce98e51b04d58945a301e639e02b6998af29fdfd61a7b8afdd07bbfc479d4a  KaTeX_Math-Italic.ttf
    1ece03f79f95277d57dc7f6b435a74e1379b0d46104a8530286b60ff49369ea0  KaTeX_SansSerif-Bold.ttf
    3931dd81faed86ba021bb2bbdc36f5bed9a38d6b4f4077aca59b265aa1b02083  KaTeX_SansSerif-Italic.ttf
    f36ea897e19f4a2e571d1e900e4e3710e438deb05a842486045ba0a3e616a4ad  KaTeX_SansSerif-Regular.ttf
    1c67f068fea8bb09bf099c088b1cf64bd27516a6e07f4684344873564bb66a67  KaTeX_Script-Regular.ttf
    95b6d2f1a50173bfedb8c63e1d1c99b10427d0a4df4201cb44513b226951a22b  KaTeX_Size1-Regular.ttf
    a6b2099fb555c60e3a0db3a08842ebf1d732c6eb4e4bf44913613bed4fc4e39b  KaTeX_Size2-Regular.ttf
    500e04d54f0d51666332c9d2089aa803be22aa878eca539e59fa53c6e522b082  KaTeX_Size3-Regular.ttf
    c647367d1dd4e162468717d020e1fc0f1dc5c26ebfdffbe55261713bf88c5877  KaTeX_Size4-Regular.ttf
    f01f3e87d9c6a61c0c081ceb577abd864eb00a612f7ac1620dd6915fad2ef5aa  KaTeX_Typewriter-Regular.ttf

To update: change the `ratex-*` versions in `crates/app/Cargo.toml` by the intake rule, download the same version of `ratex-katex-fonts`, check its sha256 against crates.io, copy its `fonts/` folder here, and replace the hashes.
