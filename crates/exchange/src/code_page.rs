//! The code page of a file that is no Unicode. A schedule file is written in the code page of the computer that saved it, and nothing in it
//! says which one: a file from Tehran, Moscow or Shanghai came in with wrong letters, without a word (31 Dec 2026). The letters tell. Every
//! code page is tried, and the one whose words look most like a language wins: other scripts by how common each letter is, Chinese, Japanese and
//! Korean by where the first of two bytes lies, Latin ones by whether ONE language has all the accents. Where nothing is sure the file is read
//! as Windows-1252, as before, and the person who imports it can choose. The rule is the website's (xer-core.js); both read the same samples.
use encoding_rs::{BIG5, EUC_KR, Encoding, GB18030, SHIFT_JIS, WINDOWS_874, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252, WINDOWS_1253, WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257};
use std::collections::HashMap;

/// A code page a person can choose: its name for the command line, the letters it is for, and what it is called elsewhere.
#[derive(Clone, Copy, Debug)]
pub struct Page { pub name: &'static str, pub says: &'static str, pub shown: &'static str, encoding: &'static Encoding }
impl PartialEq for Page { fn eq(&self, other: &Self) -> bool { self.name == other.name } }
impl Eq for Page {}

/// Every page SAM reads, the most common one first.
pub const PAGES: [Page; 14] = [
    Page { name: "windows1252", says: "Western European letters", shown: "Windows-1252", encoding: WINDOWS_1252 },
    Page { name: "windows1256", says: "Arabic or Persian letters", shown: "Windows-1256", encoding: WINDOWS_1256 },
    Page { name: "windows1251", says: "Cyrillic letters", shown: "Windows-1251", encoding: WINDOWS_1251 },
    Page { name: "windows1254", says: "Turkish letters", shown: "Windows-1254", encoding: WINDOWS_1254 },
    Page { name: "windows1250", says: "Central European letters", shown: "Windows-1250", encoding: WINDOWS_1250 },
    Page { name: "windows1253", says: "Greek letters", shown: "Windows-1253", encoding: WINDOWS_1253 },
    Page { name: "windows1255", says: "Hebrew letters", shown: "Windows-1255", encoding: WINDOWS_1255 },
    Page { name: "windows1257", says: "Baltic letters", shown: "Windows-1257", encoding: WINDOWS_1257 },
    Page { name: "windows874", says: "Thai letters", shown: "Windows-874", encoding: WINDOWS_874 },
    Page { name: "gb18030", says: "Simplified Chinese characters", shown: "GB18030", encoding: GB18030 },
    Page { name: "big5", says: "Traditional Chinese characters", shown: "Big5", encoding: BIG5 },
    Page { name: "shift_jis", says: "Japanese characters", shown: "Shift_JIS", encoding: SHIFT_JIS },
    Page { name: "euc_kr", says: "Korean characters", shown: "EUC-KR", encoding: EUC_KR },
    // Kept last: nobody chooses it, a file that is Unicode says so itself.
    Page { name: "utf8", says: "Unicode", shown: "UTF-8", encoding: encoding_rs::UTF_8 },
];

impl Page {
    pub fn parse(name: &str) -> Option<Page> {
        let plain = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        PAGES.into_iter().find(|p| plain(p.name) == plain(name))
    }
    /// The text of the file in this page; a byte the page does not have becomes U+FFFD.
    pub fn read(self, bytes: &[u8]) -> String { self.encoding.decode_without_bom_handling(bytes).0.into_owned() }
    /// A text as a computer in that country writes it, for the tests of what reads it.
    pub fn write(self, text: &str) -> Vec<u8> { self.encoding.encode(text).0.into_owned() }
}

/// The page every other one is measured against, and what a file is read in where its letters tell nothing.
const WESTERN: Page = PAGES[0];
/// The name a person gives who wants Western letters whatever SAM thinks; "windows1252" itself leaves the choice to SAM, as it always did.
pub const WESTERN_CHOSEN: &str = "western";

/// The code page of a file that is neither Unicode nor Western: such a file is made Unicode where it comes in, so that everything behind
/// that door knows two encodings, as before. None: it stays as it is.
pub fn foreign(bytes: &[u8]) -> Option<Page> {
    if bytes.is_ascii() { return None; }
    Some(page_of(bytes)).filter(|page| *page != WESTERN && page.name != "utf8")
}

/// The file as Unicode when its letters say another code page, else as it is.
pub fn unicode(bytes: Vec<u8>) -> Vec<u8> {
    match foreign(&bytes) { Some(page) => page.read(&bytes).into_bytes(), None => bytes }
}

/// What the person who imports reads about it.
pub fn note(page: Page) -> String {
    format!("The file does not say what it is written in. SAM read {}. If names look wrong, import it again and choose another File encoding.", page.says)
}

/// A file read the way a person says: `name` is one of `PAGES`, or `WESTERN_CHOSEN`; "utf8" and "windows1252" leave it to SAM.
pub fn told(bytes: Vec<u8>, name: &str) -> Result<(Vec<u8>, crate::TextEncoding), String> {
    if let Ok(encoding) = crate::TextEncoding::parse(name) { return Ok((bytes, encoding)); }
    let page = if name == WESTERN_CHOSEN { WESTERN } else { Page::parse(name).ok_or_else(|| known(name).err().unwrap_or_default())? };
    let bytes = crate::xer_zip::unpack_if_zip(bytes)?;
    // A file that is Unicode stays it, whatever was chosen: its letters would come out wrong.
    if std::str::from_utf8(&bytes).is_ok() { return Ok((bytes, crate::TextEncoding::Utf8)); }
    Ok((page.read(&bytes).into_bytes(), crate::TextEncoding::Utf8))
}

/// Whether `name` is one a person may give (`told`), for a program that asks before it reads anything.
pub fn known(name: &str) -> Result<(), String> {
    if crate::TextEncoding::parse(name).is_ok() || name == WESTERN_CHOSEN || Page::parse(name).is_some() { return Ok(()); }
    let all: Vec<&str> = PAGES.iter().skip(1).map(|p| p.name).collect();
    Err(format!("The encoding {name} is not one SAM reads. Leave it out and SAM finds it, or use one of: {}, {WESTERN_CHOSEN}.", all.join(", ")))
}

/// The first names of a file that hold letters its page decides about, for a person to look at.
pub fn names(bytes: &[u8], page: Page, most: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for cell in bytes.split(|b| matches!(b, b'\t' | b'\r' | b'\n')) {
        if out.len() == most { break; }
        if cell.len() < 4 || cell.is_ascii() || cell.len() > 400 { continue; }
        let text = page.read(cell).trim().to_owned();
        if text.chars().filter(|c| c.is_alphabetic()).count() > 2 && !out.contains(&text) { out.push(text); }
    }
    out
}

/// Below this nothing is sure.
const SURE: f64 = 0.3;
/// How many bytes above 127 are enough.
const ENOUGH: usize = 6000;

const SCRIPTS: [(&str, &str); 9] = [
    ("windows1256", "ايرنلموهتدبسعفكقکحجشزةطخگصپأآیىضئغچذظءثإؤژ"),
    ("windows1251", "оеаинтрсвлкмпдуяыьзбгйчжхшюцщфэъёіїєґ"),
    ("windows1253", "αοιτεσνηυρκπμλςάίόέωδγήύχθβφώξζψϊ"),
    ("windows1255", "יוהלארתבנשמןדכםפחקעצגטסזךףץ"),
    ("windows874", "านรกอเงมยลวดทสตะปบคหแจพชขใไผซธภฐญณศษถฟโฝฉฎฏฑฒฬฮฤ่้็์ิีึืุูัำ๊๋ํ"),
    ("gb18030", "工程施安装基础土建设计地面结构混凝钢筋管道路桥梁水电备验收开完成项目合同审批图纸采购运输楼层屋顶墙体门窗第一二三四五六七八九十个的和与及区段板柱桩挖填测试调机房清理准主次大小上下内外进出场护拆除支模浇筑养防保温消火暖通风空照明系统交付竣始束货制作加订材料给排污井站泵阀线缆箱配变压器号期"),
    ("big5", "工程施安裝基礎土建設計地面結構混凝鋼筋管道路橋樑水電備驗收開完成項目合同審批圖紙採購運輸樓層屋頂牆體門窗第一二三四五六七八九十個的和與及區段板柱樁挖填測試調機房清理準主次大小上下內外進出場護拆除支模澆築養防保溫消火暖通風空照明系統交付竣始結束貨製作加訂材料給排污井站泵閥線纜箱配變壓器號期"),
    ("shift_jis", "のにをはがとでたしてるれなコンクリトールスタアイルドパネブロッ工事基礎設計施建築電気配管鉄骨組立検査完了開始掘削打設型枠仕上内外装準備承認図面作成搬入"),
    ("euc_kr", "기공사시지설치도관리계단이가서전구조장비수정물부대하고철근콘크리트토목건축배검작성완료승인도면제출입반마감내외부착터골타방수천"),
];
/// The accents of each language that writes in the page.
const LATIN: [(&str, &str); 4] = [
    ("windows1252", "éèêëàâîïôùûüçœæ áéíóúüñ ãáâàçéêíóôõú äöüß åäöé æøåé àèéìíòóù áðéíóúýþæö àéèíïóòúüç éëïöü"),
    ("windows1254", "çğıöşüâîû"),
    ("windows1250", "ąćęłńóśźż áčďéěíňóřšťúůýž áäčďéíĺľňóôŕšťúýž áéíóöőúüű ăâîşţ čćžšđ"),
    ("windows1257", "ąčęėįšųūž āčēģīķļņšūž äõöüšž"),
];

/// The page `bytes` is written in, as far as its letters tell.
pub fn page_of(bytes: &[u8]) -> Page {
    if std::str::from_utf8(bytes).is_ok() { return PAGES[PAGES.len() - 1]; }
    // A sign on its own tells nothing: every file's list of currencies has a pound, a yen and a euro.
    let words: Vec<&[u8]> = words(bytes).into_iter().filter(|w| w.len() > 1 || w[0] > 0xbf).collect();
    let (mut best, mut top) = ("windows1252", SURE);
    for (name, languages) in LATIN {
        let fits = latin(name, &words, languages);
        if fits > top + 0.001 { (best, top) = (name, fits); }
    }
    for (name, common) in SCRIPTS {
        let fits = script(name, &words, common);
        if fits > top + 0.001 { (best, top) = (name, fits); }
    }
    Page::parse(best).unwrap_or(PAGES[0])
}

/// The words that hold a byte above 127.
fn words(b: &[u8]) -> Vec<&[u8]> {
    let (mut out, mut got, mut i) = (vec![], 0, 0);
    while i < b.len() && got < ENOUGH {
        if b[i] < 128 { i += 1; continue; }
        let mut from = i;
        while from > 0 && b[from - 1].is_ascii_alphabetic() { from -= 1; }
        let mut to = i;
        // The second byte of a letter of two may be a sign or a digit's neighbour from 64 on.
        while to < b.len() && (b[to] > 127 || b[to].is_ascii_alphabetic() || ((64..127).contains(&b[to]) && to > from && b[to - 1] > 127)) {
            got += usize::from(b[to] > 127);
            to += 1;
        }
        out.push(&b[from..to]);
        i = to.max(i + 1);
    }
    out
}

fn read(name: &str, bytes: &[u8]) -> String { Page::parse(name).map(|p| p.read(bytes)).unwrap_or_default() }

/// How much of the text reads as this script, 1 at best.
fn script(name: &str, words: &[&[u8]], common: &str) -> f64 {
    let wide = matches!(name, "gb18030" | "big5" | "shift_jis" | "euc_kr");
    let many = common.chars().count() as f64;
    let mut rank: HashMap<char, f64> = HashMap::new();
    for (i, c) in common.chars().enumerate() { rank.entry(c).or_insert(if wide { 1. } else { 1. - 0.75 * i as f64 / many }); }
    let (mut sum, mut count) = (0., 0usize);
    for w in words {
        if wide {
            let mut i = 0;
            while i < w.len() {
                let x = w[i];
                if x < 128 { i += 1; continue; }
                count += 1;
                if name == "shift_jis" && (0xa1..0xe0).contains(&x) { sum -= 0.4; i += 1; continue; }
                let Some(&y) = w.get(i + 1).filter(|y| **y >= 64) else { sum -= 1.; i += 1; continue };
                let text = read(name, &w[i..i + 2]);
                i += 2;
                let mut letters = text.chars();
                sum += match (letters.next(), letters.next()) {
                    (Some(c), None) if rank.contains_key(&c) => 1.,
                    (Some('\u{fffd}'), _) | (_, Some(_)) | (None, _) => -1.,
                    // Where the first byte lies says how common the letter is.
                    _ => match name {
                        "gb18030" => if y < 0xa1 || x > 0xd7 { -0.4 } else if x < 0xb0 { 0. } else { 0.5 },
                        "big5" => if x < 0xa4 { 0. } else if x < 0xc7 { 0.5 } else { -0.4 },
                        "euc_kr" => if x < 0xb0 { 0. } else if x < 0xc9 { 0.5 } else { -0.4 },
                        _ => if x == 0x81 { 0.3 } else if x < 0x84 { 0.8 } else if x > 0x87 && x < 0x98 { 0.5 } else { -0.4 },
                    },
                };
            }
            continue;
        }
        let text = read(name, w);
        // Letters of this script beside Latin ones, or a Russian word with no vowel, are another page's.
        let vowels = "аеёиоуыэюяіїє";
        let odd = text.chars().any(|c| c.is_ascii_alphabetic()) || w.len() < 2
            || (name == "windows1251" && !text.chars().flat_map(char::to_lowercase).any(|c| vowels.contains(c)));
        let mut before: Option<char> = None;
        for c in text.chars() {
            if c.is_ascii() { before = None; continue; }
            let low = c.to_lowercase().next().unwrap_or(c);
            let mut value = if odd { -0.3 } else if let Some(v) = rank.get(&low) { *v } else if c == '\u{fffd}' { -1. } else if ('\u{c0}'..='\u{24f}').contains(&c) { -0.5 } else { -0.2 };
            // A capital in the middle of a word.
            if before.is_some_and(char::is_lowercase) && c != low { value = -0.6; }
            sum += value;
            count += 1;
            before = Some(c);
        }
    }
    if count > 1 { sum / count as f64 } else { -1. }
}

/// The share of the accents that one single language explains.
fn latin(name: &str, words: &[&[u8]], languages: &str) -> f64 {
    let first = name == "windows1252";
    let (mut all, mut inside) = (0usize, 0usize);
    let mut seen: HashMap<char, usize> = HashMap::new();
    for w in words {
        let text: Vec<char> = read(name, w).chars().collect();
        let plain = text.iter().any(char::is_ascii_alphabetic);
        let mut n = 0;
        for (i, &c) in text.iter().enumerate() {
            if c.is_ascii() { continue; }
            let next = text.get(i + 1).copied();
            // A cubic metre in the page of Central Europe.
            if c == 'ł' && next.is_none() && ["mł", "cmł", "dmł", "mmł", "ydł", "ftł", "inł"].contains(&text.iter().collect::<String>().to_lowercase().as_str()) { continue; }
            // Signs nobody writes in a name.
            if "‹›¨ˇ¸†‡ˆ‰˜‚¶¤¦".contains(c) || ('\u{80}'..='\u{9f}').contains(&c) { *seen.entry('?').or_default() += 1; n += 1; continue; }
            let letter = "ŠŽŒŸšžœƒ".contains(c) || (('\u{c0}'..='\u{24f}').contains(&c) && !matches!(c, '\u{d7}' | '\u{f7}'));
            if !letter && !(i > 0 && text[i - 1].is_ascii_alphabetic() && next.is_some_and(|x| x.is_ascii_lowercase()) && !"’'‐–·\u{ad}".contains(c)) {
                if !plain && text.len() > 2 { n += 1; }
                continue;
            }
            let mut c = if c == 'İ' { 'ı' } else if letter { c.to_lowercase().next().unwrap_or(c) } else { '?' };
            // Never written like that where these letters are at home.
            if first {
                let not = |allowed: &str| next.is_some_and(|x| !allowed.contains(x.to_lowercase().next().unwrap_or(x)));
                if (c == 'ñ' && not("aeiouáéíóú")) || (c == 'ã' && not("oe")) || (c == 'õ' && not("es")) || (c == 'è' && next.is_some_and(|x| "aeiouk".contains(x.to_ascii_lowercase())))
                    || (c == 'ý' && next.is_none() && text.len() > 4) || (c == 'þ' && not("aeiouyáéíóúýöærvj")) { c = '?'; }
            }
            *seen.entry(c).or_default() += 1;
            n += 1;
        }
        all += n;
        if plain || n < 2 { inside += n; }
    }
    // Only signs, such as a degree or a dash: they stand at the same place in all of these.
    if all == 0 { return 0.5; }
    let all = all as f64;
    let nordic = seen.keys().any(|c| "áéíóúæö".contains(*c));
    let best = languages.split(' ').map(|l| {
        let known: usize = seen.iter().filter(|(c, _)| l.contains(**c)).map(|(_, n)| n).sum();
        known as f64 / all * if l.contains('þ') && !nordic { 0.97 } else { 1. }
    }).fold(0., f64::max);
    inside as f64 / all * best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up names of a building job, as somebody in each country writes them.
    const JOBS: [(&str, &str); 14] = [
        ("windows1256", "تجهيز کارگاه|خاکبرداري پي|بتن ريزي فونداسيون|نصب اسکلت فلزي"),
        ("windows1256", "أعمال الحفر|صب الخرسانة للأساسات|تركيب الهيكل المعدني|تسليم المشروع"),
        ("windows1251", "Земляные работы|Устройство фундамента|Монтаж металлоконструкций|Сдача объекта"),
        ("windows1254", "Kazı işleri|Temel betonu dökülmesi|Çelik montajı|Geçici kabul ve teslim, İnşaat sonu"),
        ("windows1250", "Roboty ziemne|Wylewanie ław fundamentowych|Montaż konstrukcji stalowej|Odbiór końcowy, próby szczelności"),
        ("windows1253", "Εκσκαφές|Σκυροδέτηση θεμελίων|Τοποθέτηση μεταλλικού σκελετού|Παράδοση έργου"),
        ("windows1255", "עבודות עפר|יציקת יסודות|הרכבת שלד פלדה|מסירת הפרויקט"),
        ("windows1257", "Žemės darbai|Pamatų betonavimas|Plieno konstrukcijų montavimas|Darbų pridavimas užsakovui, įrengimas"),
        ("windows874", "งานขุดดิน|เทคอนกรีตฐานราก|ติดตั้งโครงสร้างเหล็ก|ส่งมอบงาน"),
        ("gb18030", "土方开挖|基础混凝土浇筑|钢结构安装|竣工验收"),
        ("big5", "土方開挖|基礎混凝土澆築|鋼結構安裝|竣工驗收"),
        ("shift_jis", "掘削工事|基礎コンクリート打設|鉄骨建方|完了検査"),
        ("euc_kr", "토공사|기초 콘크리트 타설|철골 설치|준공 검사"),
        ("windows1252", "Terrassement général|Bétonnage des fondations|Montage de la charpente métallique|Réception des travaux, clé remise à l'hôtel"),
    ];

    fn file(names: &str) -> String {
        let rows: String = names.split('|').enumerate().map(|(n, name)| format!("%R\t{n}\tA{n}000\t{name}\r\n")).collect();
        format!("ERMHDR\t19.12\t2026-12-31\tProject\r\n%T\tTASK\r\n%F\ttask_id\ttask_code\ttask_name\r\n{rows}%E\r\n")
    }

    #[test]
    fn a_file_says_its_code_page_by_its_letters() {
        for (name, names) in JOBS {
            let text = file(names);
            let page = Page::parse(name).unwrap();
            let (bytes, _, lost) = page.encoding.encode(&text);
            assert!(!lost, "{name} cannot write {names}");
            assert_eq!(page_of(&bytes).name, name, "{names}");
            assert_eq!(page.read(&bytes), text);
        }
    }

    /// What SAM does with such a file at its door, and what a person may say instead.
    #[test]
    fn a_file_in_another_code_page_comes_in_as_unicode() {
        let text = file("تجهيز کارگاه|خاکبرداري پي|بتن ريزي فونداسيون");
        let bytes = WINDOWS_1256.encode(&text).0.into_owned();
        assert_eq!(foreign(&bytes).map(|p| p.says), Some("Arabic or Persian letters"));
        assert_eq!(unicode(bytes.clone()), text.as_bytes());
        assert_eq!(names(&bytes, Page::parse("windows1256").unwrap(), 2), ["تجهيز کارگاه", "خاکبرداري پي"]);
        // SAM's own judgement, a page a person chose, and Western letters whatever SAM thinks.
        assert_eq!(told(bytes.clone(), "windows1252").unwrap().0, bytes);
        assert_eq!(told(bytes.clone(), "windows1256").unwrap().0, text.as_bytes());
        assert_eq!(told(bytes.clone(), WESTERN_CHOSEN).unwrap().0, WINDOWS_1252.decode_without_bom_handling(&bytes).0.as_bytes());
        assert_eq!(told(text.clone().into_bytes(), "windows1251").unwrap().0, text.as_bytes(), "a file that is Unicode stays it");
        assert!(told(bytes, "koi7").is_err());
        // Read as a schedule: the letters are right, the note says how, and what is kept is Unicode.
        let (document, _) = crate::XerDocument::parse_detected(WINDOWS_1256.encode(&text).0.into_owned()).unwrap();
        assert_eq!(document.table("TASK").unwrap().rows[0][2], "تجهيز کارگاه");
        let western = file("Terrassement général|Bétonnage");
        assert!(foreign(&WINDOWS_1252.encode(&western).0).is_none() && foreign(b"plain").is_none() && foreign(western.as_bytes()).is_none());
    }

    #[test]
    fn unicode_and_plain_files_stay_as_they_are_and_signs_alone_say_nothing() {
        assert_eq!(page_of(file("نصب پمپ").as_bytes()).name, "utf8");
        assert_eq!(page_of(file("Pour slab").as_bytes()).name, "utf8");
        // The pound, the yen and the euro of a list of currencies.
        assert_eq!(page_of(b"%T\tCURRTYPE\r\n%R\t1\t\xa3\r\n%R\t2\t\xa5\r\n%R\t3\t\x80\r\n").name, "windows1252");
        assert_eq!(page_of(&WINDOWS_1252.encode("%R\t1\tCaf\u{e9}\r\n").0).name, "windows1252");
        for page in PAGES { assert_eq!(Page::parse(page.name), Some(page)); }
        assert_eq!(Page::parse("Windows-1256").map(|p| p.says), Some("Arabic or Persian letters"));
        assert!(Page::parse("nothing").is_none());
    }

    /// An English file has hardly more than the signs of its currencies, quotes and dashes, sizes and degrees. None of them may turn it
    /// into another script, one alone or all together.
    #[test]
    fn the_signs_of_an_english_file_leave_it_western() {
        let signs = ["Owner\u{2019}s review", "Level 2 \u{2013} framing", "Phase 1 \u{2014} civil", "\u{201c}As built\u{201d} drawings", "Pour 120 m\u{b3}", "Slab 450 m\u{b2}", "Cure at 25\u{b0}C", "2\u{bd} in. pipe",
            "\u{d8}300 pile", "\u{b1}5 mm survey", "Sub\u{ae} valves", "Shop drawings\u{2026}", "\u{2022} Mobilize", "Area A\u{a0}\u{a0}B", "\u{a7}3.2 submittal", "Caf\u{e9} fit-out", "Qu\u{e9}bec permit", "\u{a3}\t\u{20ac}\t\u{a5}"];
        for text in signs.iter().map(|s| (*s).to_owned()).chain([signs.join("|"), format!("{0}|{0}|{0}", signs[..4].join("|"))]) {
            let bytes = WINDOWS_1252.encode(&file(&text)).0.into_owned();
            assert!(foreign(&bytes).is_none(), "{text} is read as {}", page_of(&bytes).name);
        }
        // Files of this computer, where SAM_WESTERN_FILES names a text file with their paths; nothing of them is shown.
        let Some(list) = std::env::var_os("SAM_WESTERN_FILES") else { return };
        let list = std::fs::read_to_string(list).unwrap();
        let read: Vec<bool> = list.lines().filter(|l| !l.is_empty()).map(|path| foreign(&std::fs::read(path).unwrap()).is_none()).collect();
        println!("{} files, {} stay western", read.len(), read.iter().filter(|w| **w).count());
        assert!(read.iter().all(|w| *w));
    }

    /// The website's samples (607 made-up files in 24 languages), where they are on this computer: SAM_CODE_PAGES names their folder.
    #[test]
    fn the_samples_read_as_on_the_website() {
        let Some(dir) = std::env::var_os("SAM_CODE_PAGES").map(std::path::PathBuf::from) else { return };
        let jobs: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(dir.join("jobs.json")).unwrap()).unwrap();
        let mut wrong: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for job in &jobs {
            let name = job["file"].as_str().unwrap().rsplit(['\\', '/']).next().unwrap();
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let read = page_of(&bytes).read(&bytes);
            if read != job["text"].as_str().unwrap() { wrong.entry(job["kind"].as_str().unwrap().to_owned()).or_default().push(format!("{name} as {}", page_of(&bytes).name)); }
        }
        for (kind, files) in &wrong { println!("{kind}: {} wrong\n  {}", files.len(), files.join("\n  ")); }
        assert!(wrong.get("all").is_none(), "with all names every file is read right");
    }
}
