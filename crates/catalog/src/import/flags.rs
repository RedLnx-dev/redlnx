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

//! `ratings_flags` bitfield: bit 0-2 rating 0-5 · bit 3 pick · bit 4 reject ·
//! bit 5-7 color label (0=none 1=red 2=yellow 3=green 4=blue 5=purple
//! 6=custom). Shared layout for import and the XMP write-back.

pub const RATING_MASK: i32 = 0b0000_0111;
pub const PICK_BIT: i32 = 1 << 3;
pub const REJECT_BIT: i32 = 1 << 4;
pub const COLOR_LABEL_SHIFT: u32 = 5;
pub const COLOR_LABEL_MASK: i32 = 0b111 << COLOR_LABEL_SHIFT;

pub const COLOR_NONE: i32 = 0;
pub const COLOR_RED: i32 = 1;
pub const COLOR_YELLOW: i32 = 2;
pub const COLOR_GREEN: i32 = 3;
pub const COLOR_BLUE: i32 = 4;
pub const COLOR_PURPLE: i32 = 5;
pub const COLOR_CUSTOM: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RatingsFlags {
    pub rating: u8,
    pub pick: bool,
    pub reject: bool,
    pub color_label: i32,
}

/// An lrcat catalog stores a label as the text of its label set in the language
/// its editor ran in, never as a colour. Label sets are positional (label1..label5
/// = red..purple), so every name resolves to its slot: the colour names of every
/// locale of the editor that writes the catalog (Photo / Collection / Folder
/// label menus), its factory label sets, and `Nessuno`, written by an earlier
/// Italian release. Anything else is a user-custom label.
const LRCAT_LABEL_NAMES: &[(&str, i32)] = &[
    ("a imprimer", COLOR_PURPLE),
    ("a supprimer", COLOR_RED),
    ("aby usunąć", COLOR_RED),
    ("aby wydrukować", COLOR_PURPLE),
    ("afdrukken", COLOR_PURPLE),
    ("akzeptabel", COLOR_GREEN),
    ("amarelo", COLOR_YELLOW),
    ("amarilla", COLOR_YELLOW),
    ("amarillo", COLOR_YELLOW),
    ("andra", COLOR_YELLOW),
    ("andre", COLOR_YELLOW),
    ("approuvé", COLOR_GREEN),
    ("approvato", COLOR_GREEN),
    ("approved", COLOR_GREEN),
    ("aprobado", COLOR_GREEN),
    ("aprovado", COLOR_GREEN),
    ("att göra", COLOR_PURPLE),
    ("att skriva ut", COLOR_PURPLE),
    ("att ta bort", COLOR_RED),
    ("aucun", COLOR_NONE),
    ("aucun libellé", COLOR_NONE),
    ("aufgabe", COLOR_PURPLE),
    ("auswählen", COLOR_RED),
    ("azul", COLOR_BLUE),
    ("blau", COLOR_BLUE),
    ("blauw", COLOR_BLUE),
    ("bleu", COLOR_BLUE),
    ("blu", COLOR_BLUE),
    ("blue", COLOR_BLUE),
    ("blå", COLOR_BLUE),
    ("bom para uso", COLOR_GREEN),
    ("bon pour l'utilisation", COLOR_GREEN),
    ("brak", COLOR_NONE),
    ("brak etykiety", COLOR_NONE),
    ("bueno para su uso", COLOR_GREEN),
    ("buona", COLOR_GREEN),
    ("color correction needed", COLOR_YELLOW),
    ("consulter", COLOR_BLUE),
    ("controleren", COLOR_BLUE),
    ("corrección de color necesaria", COLOR_YELLOW),
    ("correction colorimétrique requise", COLOR_YELLOW),
    ("correzione colore necessaria", COLOR_YELLOW),
    ("correção de cor necessária", COLOR_YELLOW),
    ("czerwony", COLOR_RED),
    ("da eliminare", COLOR_RED),
    ("da fare", COLOR_PURPLE),
    ("da rivedere", COLOR_BLUE),
    ("da stampare", COLOR_PURPLE),
    ("do wykonania", COLOR_PURPLE),
    ("dobre do użytku", COLOR_GREEN),
    ("drucken", COLOR_PURPLE),
    ("drugi", COLOR_YELLOW),
    ("farbkorrektur erforderlich", COLOR_YELLOW),
    ("fargekorrigering kreves", COLOR_YELLOW),
    ("fioletowy", COLOR_PURPLE),
    ("färgkorrigering behövs", COLOR_YELLOW),
    ("geel", COLOR_YELLOW),
    ("geen", COLOR_NONE),
    ("geen label", COLOR_NONE),
    ("gelb", COLOR_YELLOW),
    ("genehmigt", COLOR_GREEN),
    ("gialla", COLOR_YELLOW),
    ("giallo", COLOR_YELLOW),
    ("gjennomgang", COLOR_BLUE),
    ("gjøremål", COLOR_PURPLE),
    ("god å bruke", COLOR_GREEN),
    ("godkjent", COLOR_GREEN),
    ("godkänd", COLOR_GREEN),
    ("goedgekeurd", COLOR_GREEN),
    ("good to use", COLOR_GREEN),
    ("green", COLOR_GREEN),
    ("groen", COLOR_GREEN),
    ("grön", COLOR_GREEN),
    ("grønn", COLOR_GREEN),
    ("grün", COLOR_GREEN),
    ("gul", COLOR_YELLOW),
    ("ingen", COLOR_NONE),
    ("ingen etikett", COLOR_NONE),
    ("inget", COLOR_NONE),
    ("jaune", COLOR_YELLOW),
    ("kan användas", COLOR_GREEN),
    ("keine beschriftung", COLOR_NONE),
    ("klaar voor gebruik", COLOR_GREEN),
    ("kleurcorrectie vereist", COLOR_YELLOW),
    ("lila", COLOR_PURPLE),
    ("lilla", COLOR_PURPLE),
    ("löschen", COLOR_RED),
    ("nada", COLOR_NONE),
    ("nenhum", COLOR_NONE),
    ("nessuna", COLOR_NONE),
    ("nessuna etichetta", COLOR_NONE),
    ("nessuno", COLOR_NONE),
    ("niebieski", COLOR_BLUE),
    ("ninguna", COLOR_NONE),
    ("ninguna etiqueta", COLOR_NONE),
    ("ninguno", COLOR_NONE),
    ("none", COLOR_NONE),
    ("ohne", COLOR_NONE),
    ("paars", COLOR_PURPLE),
    ("para eliminar", COLOR_RED),
    ("para exclusão", COLOR_RED),
    ("para impressão", COLOR_PURPLE),
    ("para imprimir", COLOR_PURPLE),
    ("purple", COLOR_PURPLE),
    ("púrpura", COLOR_PURPLE),
    ("recension", COLOR_BLUE),
    ("recenzja", COLOR_BLUE),
    ("red", COLOR_RED),
    ("retoque necessário", COLOR_BLUE),
    ("retoques necesarios", COLOR_BLUE),
    ("retouche nécessaire", COLOR_BLUE),
    ("retoucheren vereist", COLOR_BLUE),
    ("retouching needed", COLOR_BLUE),
    ("retusche erforderlich", COLOR_BLUE),
    ("retuschering behövs", COLOR_BLUE),
    ("retusjering kreves", COLOR_BLUE),
    ("review", COLOR_BLUE),
    ("revisar", COLOR_BLUE),
    ("ritocco necessario", COLOR_BLUE),
    ("roja", COLOR_RED),
    ("rojo", COLOR_RED),
    ("rood", COLOR_RED),
    ("rossa", COLOR_RED),
    ("rosso", COLOR_RED),
    ("rot", COLOR_RED),
    ("rouge", COLOR_RED),
    ("röd", COLOR_RED),
    ("rød", COLOR_RED),
    ("second", COLOR_YELLOW),
    ("seconde", COLOR_YELLOW),
    ("secondo", COLOR_YELLOW),
    ("segundo", COLOR_YELLOW),
    ("seleccionar", COLOR_RED),
    ("selecionar", COLOR_RED),
    ("select", COLOR_RED),
    ("selecteren", COLOR_RED),
    ("selezionato", COLOR_RED),
    ("sem rótulo", COLOR_NONE),
    ("skal skrives ut", COLOR_PURPLE),
    ("skal slettes", COLOR_RED),
    ("sélectionner", COLOR_RED),
    ("taken", COLOR_PURPLE),
    ("tareas por hacer", COLOR_PURPLE),
    ("tarefas", COLOR_PURPLE),
    ("to delete", COLOR_RED),
    ("to do", COLOR_PURPLE),
    ("to print", COLOR_PURPLE),
    ("tweede", COLOR_YELLOW),
    ("tâche en instance", COLOR_PURPLE),
    ("velg", COLOR_RED),
    ("verde", COLOR_GREEN),
    ("vermelho", COLOR_RED),
    ("vert", COLOR_GREEN),
    ("verwijderen", COLOR_RED),
    ("viola", COLOR_PURPLE),
    ("violet", COLOR_PURPLE),
    ("välj", COLOR_RED),
    ("wybierz", COLOR_RED),
    ("wymagana korekcja kolorów", COLOR_YELLOW),
    ("wymagany retusz", COLOR_BLUE),
    ("yellow", COLOR_YELLOW),
    ("zatwierdzone", COLOR_GREEN),
    ("zielony", COLOR_GREEN),
    ("zweite wahl", COLOR_YELLOW),
    ("überprüfung", COLOR_BLUE),
    ("żółty", COLOR_YELLOW),
    ("без метки", COLOR_NONE),
    ("второй", COLOR_YELLOW),
    ("выбрать", COLOR_RED),
    ("для удаления", COLOR_RED),
    ("желтый", COLOR_YELLOW),
    ("зеленый", COLOR_GREEN),
    ("красный", COLOR_RED),
    ("на печать", COLOR_PURPLE),
    ("нет", COLOR_NONE),
    ("подходит для использования", COLOR_GREEN),
    ("рецензия", COLOR_BLUE),
    ("синий", COLOR_BLUE),
    ("текущие задачи", COLOR_PURPLE),
    ("требуется ретуширование", COLOR_BLUE),
    ("требуется цветокоррекция", COLOR_YELLOW),
    ("утверждено", COLOR_GREEN),
    ("фиолетовый", COLOR_PURPLE),
    ("จำเป็นต้องแก้ไขสี", COLOR_YELLOW),
    ("ตรวจสอบ", COLOR_BLUE),
    ("ต้องรีทัช", COLOR_BLUE),
    ("ที่สอง", COLOR_YELLOW),
    ("สิ่งที่ต้องทำ", COLOR_PURPLE),
    ("สีน้ำเงิน", COLOR_BLUE),
    ("สีฟ้า", COLOR_BLUE),
    ("สีม่วง", COLOR_PURPLE),
    ("สีเขียว", COLOR_GREEN),
    ("สีเหลือง", COLOR_YELLOW),
    ("สีแดง", COLOR_RED),
    ("อนุมัติ", COLOR_GREEN),
    ("เพื่อพิมพ์", COLOR_PURPLE),
    ("เพื่อลบ", COLOR_RED),
    ("เลือก", COLOR_RED),
    ("ใช้งานได้ดี", COLOR_GREEN),
    ("ไม่มี", COLOR_NONE),
    ("ไม่มีป้าย", COLOR_NONE),
    ("なし", COLOR_NONE),
    ("イエロー", COLOR_YELLOW),
    ("カラー補正が必要", COLOR_YELLOW),
    ("グリーン", COLOR_GREEN),
    ("パープル", COLOR_PURPLE),
    ("ブルー", COLOR_BLUE),
    ("プリント対象", COLOR_PURPLE),
    ("ラベルなし", COLOR_NONE),
    ("レタッチが必要", COLOR_BLUE),
    ("レッド", COLOR_RED),
    ("予定", COLOR_PURPLE),
    ("使用可能", COLOR_GREEN),
    ("削除対象", COLOR_RED),
    ("可以使用", COLOR_GREEN),
    ("可供使用", COLOR_GREEN),
    ("可列印", COLOR_PURPLE),
    ("可删除", COLOR_RED),
    ("可刪除", COLOR_RED),
    ("可打印", COLOR_PURPLE),
    ("审阅", COLOR_BLUE),
    ("審核", COLOR_BLUE),
    ("已批准", COLOR_GREEN),
    ("待办事宜", COLOR_PURPLE),
    ("待處理", COLOR_PURPLE),
    ("承認済み", COLOR_GREEN),
    ("无", COLOR_NONE),
    ("无标签", COLOR_NONE),
    ("無", COLOR_NONE),
    ("無標籤", COLOR_NONE),
    ("確認", COLOR_BLUE),
    ("秒", COLOR_YELLOW),
    ("第二", COLOR_YELLOW),
    ("紅色", COLOR_RED),
    ("紫色", COLOR_PURPLE),
    ("綠色", COLOR_GREEN),
    ("红色", COLOR_RED),
    ("绿色", COLOR_GREEN),
    ("蓝色", COLOR_BLUE),
    ("藍色", COLOR_BLUE),
    ("选择", COLOR_RED),
    ("選取", COLOR_RED),
    ("選択", COLOR_RED),
    ("需要修飾", COLOR_BLUE),
    ("需要修饰", COLOR_BLUE),
    ("需要校正顏色", COLOR_YELLOW),
    ("需要校正颜色", COLOR_YELLOW),
    ("黃色", COLOR_YELLOW),
    ("黄色", COLOR_YELLOW),
    ("검토", COLOR_BLUE),
    ("검토 완료", COLOR_GREEN),
    ("노랑", COLOR_YELLOW),
    ("두 번째", COLOR_YELLOW),
    ("레이블 없음", COLOR_NONE),
    ("빨강", COLOR_RED),
    ("사용 가능", COLOR_GREEN),
    ("삭제 대상", COLOR_RED),
    ("색상 교정 필요", COLOR_YELLOW),
    ("선택", COLOR_RED),
    ("손질 필요", COLOR_BLUE),
    ("없음", COLOR_NONE),
    ("인쇄 대상", COLOR_PURPLE),
    ("자주", COLOR_PURPLE),
    ("초록", COLOR_GREEN),
    ("파랑", COLOR_BLUE),
    ("할 일", COLOR_PURPLE),
];

pub fn color_label_code(label: Option<&str>) -> i32 {
    let Some(label) = label.map(str::trim).filter(|value| !value.is_empty()) else {
        return COLOR_NONE;
    };
    let label = label.to_lowercase();
    LRCAT_LABEL_NAMES
        .iter()
        .find_map(|(name, code)| (*name == label).then_some(*code))
        .unwrap_or(COLOR_CUSTOM)
}

pub fn encode(rating: Option<i8>, pick_status: Option<i8>, color_label: Option<&str>) -> i32 {
    let rating = rating.unwrap_or(0).clamp(0, 5) as i32;
    let mut flags = rating & RATING_MASK;
    if pick_status == Some(1) {
        flags |= PICK_BIT;
    }
    if pick_status == Some(-1) {
        flags |= REJECT_BIT;
    }
    flags | (color_label_code(color_label) << COLOR_LABEL_SHIFT)
}

pub fn decode(flags: i32) -> RatingsFlags {
    RatingsFlags {
        rating: (flags & RATING_MASK).min(5) as u8,
        pick: flags & PICK_BIT != 0,
        reject: flags & REJECT_BIT != 0,
        color_label: (flags & COLOR_LABEL_MASK) >> COLOR_LABEL_SHIFT,
    }
}
