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

//! The CLIP-vs-scene measurement as one self-contained page.
//!
//! Shares the preflight stylesheet. The decision rule is printed above the
//! numbers: it was fixed before the measurement ran.

use super::super::report_html::{CSS, escape};
use super::ProbeSummary;

pub fn render(summary: &ProbeSummary) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>CLIP vs scene model — {photos} photos</title><style>{CSS}</style></head><body>\
         <header><h1>CLIP vs the scene model</h1>{intro}</header>\
         <section><h2>Shared label space — is CLIP better at what we already do?</h2>\
         {axes}</section>\
         <section><h2>{genre} vocabulary — does CLIP add a dimension we lack?</h2>{vocabulary}</section>\
         <section><h2>Per photo ({photos})</h2>{rows}</section>\
         </body></html>\n",
        photos = summary.photos,
        genre = escape(&summary.genre),
        intro = render_intro(summary),
        axes = render_axes(summary),
        vocabulary = render_vocabulary(summary),
        rows = render_rows(summary),
    )
}

fn render_intro(summary: &ProbeSummary) -> String {
    format!(
        "<div class=\"meta\">\
         <div><span class=\"k\">photos measured</span><span class=\"v\">{photos}</span></div>\
         <div><span class=\"k\">library embeddings read</span><span class=\"v\">{embedded}</span></div>\
         <div><span class=\"k\">model</span><span class=\"v\">{model}</span></div>\
         <div><span class=\"k\">vocabulary</span>\
         <span class=\"v\">{genre}, {status}, {labels} labels</span></div>\
         </div>\
         <p class=\"detail\">The vectors are the library's OWN — read from the semantic index, \
         not recomputed — so this measures the index the product queries. SigLIP cosines sit in \
         a narrow band and their ABSOLUTE value means nothing: read the ranking and the top-1 \
         margin, never the score alone. The vocabulary columns are shown as a per-photo softmax \
         share over the whole vocabulary, which is readable the way the scene axes are; \
         <code>probe.json</code> keeps the raw cosines.</p>\
         <h2>Decision rule (written before the numbers)</h2><ul>\
         <li>Agreement HIGH on the shared labels: CLIP says what we already say — no gain as a \
         scene classifier, whatever its margins look like.</li>\
         <li>Agreement LOW: open the per-photo table and judge the disagreements against the \
         thumbs. CLIP wins only where it is right and we are wrong.</li>\
         <li>Vocabulary CONCENTRATED on one or two labels, or margins near zero: CLIP is \
         not separating the job, it is guessing — no added dimension.</li>\
         <li>Vocabulary SPREAD across the phases with visible margins: that is the added \
         value, and it is a dimension the taxonomy cannot express today.</li>\
         </ul>",
        photos = summary.photos,
        embedded = summary.embedded,
        model = escape(&summary.model_id),
        genre = escape(&summary.genre),
        status = escape(&summary.vocabulary_status),
        labels = summary.vocabulary_labels,
    )
}

fn render_axes(summary: &ProbeSummary) -> String {
    let mut axes: Vec<&super::AxisAgreement> = summary.axes.iter().collect();
    axes.sort_by(|left, right| {
        right
            .primary
            .cmp(&left.primary)
            .then_with(|| left.axis.cmp(&right.axis))
    });
    let body = axes
        .iter()
        .map(|axis| {
            format!(
                "<tr><td>{name}{note}</td><td class=\"num\">{values}</td>\
                 <td class=\"num\">{agreed}/{total}</td><td class=\"num\">{pct:.0}%</td>\
                 <td class=\"num\">{clip:.4}</td><td class=\"num\">{scene:.4}</td></tr>",
                name = escape(&axis.axis),
                note = if axis.primary {
                    ""
                } else {
                    "<div class=\"detail\">conditional head — fires on every photo</div>"
                },
                values = axis.values,
                agreed = axis.agreed,
                total = axis.total,
                pct = axis.agreement_pct,
                clip = axis.clip_mean_margin,
                scene = axis.scene_mean_margin,
            )
        })
        .collect::<String>();
    format!(
        "<table><thead><tr><th>axis</th><th>values</th><th>same top-1</th><th>agreement</th>\
         <th>CLIP mean margin</th><th>scene mean margin</th></tr></thead><tbody>{body}</tbody></table>"
    )
}

fn render_vocabulary(summary: &ProbeSummary) -> String {
    let mut hits: Vec<&super::VocabularyHit> = summary.vocabulary.iter().collect();
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.top1_photos));
    let body = hits
        .iter()
        .map(|hit| {
            format!(
                "<tr><td>{label}</td><td class=\"num\">{photos}</td><td class=\"num\">{share:.0}%</td>\
                 <td class=\"num\">{score:.4}</td></tr>",
                label = escape(&hit.label),
                photos = hit.top1_photos,
                share = hit.mean_share * 100.0,
                score = hit.mean_score,
            )
        })
        .collect::<String>();
    format!(
        "<p class=\"spread\">labels that won at least one photo: {labels} of {vocabulary}, \
         mean top-1 margin {margin:.4}</p>\
         <table><thead><tr><th>label</th><th>photos where top-1</th><th>mean share</th>\
         <th>mean cosine</th></tr></thead>\
         <tbody>{body}</tbody></table>",
        labels = hits.len(),
        vocabulary = summary.vocabulary_labels,
        margin = summary.vocabulary_mean_margin,
    )
}

fn render_rows(summary: &ProbeSummary) -> String {
    let body = summary
        .comparisons
        .iter()
        .map(|photo| {
            let axes = photo
                .axes
                .iter()
                .map(|(axis, scene, scene_score, clip, margin)| {
                    let agreed = scene == clip;
                    format!(
                        "<div class=\"{class}\">{axis}: <strong>{scene}</strong> {scene_score:.2} \
                         &rarr; clip <strong>{clip}</strong> (margin {margin:.4})</div>",
                        class = if agreed { "detail" } else { "disagree" },
                        axis = escape(axis),
                        scene = escape(scene),
                        clip = escape(clip),
                    )
                })
                .collect::<String>();
            let vocabulary = photo
                .vocabulary_top
                .iter()
                .map(|(label, share)| format!("{} {:.1}%", escape(label), share * 100.0))
                .collect::<Vec<_>>()
                .join("<br>");
            format!(
                "<tr><td class=\"thumb\">{thumb}</td><td><div class=\"name\">{name}</div>\
                 <div class=\"path\">{path}</div></td><td>{axes}</td><td>{vocabulary}</td></tr>",
                thumb = match photo.thumb.as_ref() {
                    Some(thumb) => format!(
                        "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                        escape(thumb),
                        escape(&photo.file_name)
                    ),
                    None => "<span class=\"detail\">no preview</span>".to_string(),
                },
                name = escape(&photo.file_name),
                path = escape(&photo.raw_path),
            )
        })
        .collect::<String>();
    format!(
        "<table><thead><tr><th>thumb</th><th>file</th><th>scene &rarr; clip (shared labels)</th>\
         <th>clip {genre} top-3</th></tr></thead><tbody>{body}</tbody></table>\
         <style>.disagree{{color:#ffb454}}</style>",
        genre = escape(&summary.genre),
    )
}
