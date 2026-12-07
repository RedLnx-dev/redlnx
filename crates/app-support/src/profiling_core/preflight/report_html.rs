// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! Inline stylesheet and HTML escaping shared by the probe report: the report
//! is one self-contained file beside its `thumbs/`.

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) const CSS: &str = "\
:root{color-scheme:dark}\
body{margin:0;padding:24px;background:#131313;color:#e8e8e8;\
font:13px/1.45 'Segoe UI',system-ui,sans-serif}\
h1{font-size:20px;margin:0 0 4px}h2{font-size:14px;text-transform:uppercase;letter-spacing:.08em;\
color:#9aa0a6;margin:28px 0 10px;border-bottom:1px solid #2a2a2a;padding-bottom:6px}\
h3{font-size:13px;margin:0 0 2px}\
.verdict{font-weight:600;letter-spacing:.04em;margin:0 0 14px}\
.verdict.green{color:#5fd08a}.verdict.red{color:#ff6b6b}\
.meta{display:grid;grid-template-columns:repeat(auto-fill,minmax(320px,1fr));gap:2px 18px}\
.meta .k{display:inline-block;min-width:170px;color:#9aa0a6}\
.meta .v{color:#e8e8e8}\
.signals{display:grid;gap:8px}\
.sig{display:flex;gap:12px;padding:10px 12px;border:1px solid #2a2a2a;border-left-width:3px;\
background:#181818;border-radius:3px}\
.sig.green{border-left-color:#5fd08a}.sig.red{border-left-color:#ff6b6b}\
.sig.info{border-left-color:#6f9dd6}\
.badge{min-width:52px;font-size:11px;font-weight:700;letter-spacing:.06em;padding-top:2px}\
.sig.green .badge{color:#5fd08a}.sig.red .badge{color:#ff6b6b}.sig.info .badge{color:#6f9dd6}\
.value{margin:0;word-break:break-word}\
.detail,.path{color:#8b9096;font-size:11px;margin:2px 0 0;word-break:break-all}\
.spread{color:#9aa0a6;margin:0 0 10px}\
table{border-collapse:collapse;width:100%}\
th{text-align:left;font-size:11px;text-transform:uppercase;letter-spacing:.06em;color:#9aa0a6;\
border-bottom:1px solid #2a2a2a;padding:6px 8px}\
td{border-bottom:1px solid #202020;padding:6px 8px;vertical-align:top}\
td.num{text-align:right;font-variant-numeric:tabular-nums}\
td.thumb{width:132px}td.thumb img{width:120px;height:auto;display:block;border-radius:2px;\
background:#000}\
.name{font-weight:600}\
li{margin-bottom:6px}\
";
