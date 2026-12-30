//!.mpp files against the same files turned into XML by the original MPXJ library: SAM_MPP_SAMPLES names a folder of NAME.mpp with NAME.xml
//! beside each. Without it these pass without running; the samples are MPXJ's and are not kept here.
use sam_exchange::{msp_xml::{self, Format, MspPreview}, project_import::ImportContext};
use std::{collections::BTreeMap, path::PathBuf};

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn samples() -> Vec<PathBuf> {
    let Some(folder) = std::env::var_os("SAM_MPP_SAMPLES") else { return Vec::new() };
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "mpp")).collect();
    files.sort();
    files
}
/// What must be the same, by part, without the file's own hash and the retained source.
fn parts(preview: &MspPreview) -> BTreeMap<&'static str, String> {
    let mut document = serde_json::to_value(&preview.document).unwrap();
    let mut input = document["input"].take();
    // The rule a dated day came from is written another way (each date by itself); the days it makes are compared.
    let forget = |c: &mut serde_json::Value| { if let Some(c) = c.as_object_mut() { c.remove("mspdi_exceptions"); } };
    forget(&mut input["calendar"]);
    input["additional_calendars"].as_array_mut().into_iter().flatten().for_each(forget);
    let text = |v: &serde_json::Value| serde_json::to_string_pretty(v).unwrap();
    let mut out = BTreeMap::new();
    for (name, key) in [("project", "project"), ("calendar", "calendar"), ("other calendars", "additional_calendars"), ("wbs", "wbs"), ("activities", "activities"), ("links", "relationships"), ("resources", "resources")] {
        out.insert(name, text(&input[key]));
    }
    for (name, key) in [("names", "activity_names"), ("resource list", "resource_directory"), ("rates", "resource_rates"), ("assignments", "assignments")] {
        out.insert(name, text(&document[key]));
    }
    out
}

#[test]
fn every_sample_comes_in_as_the_xml_of_the_original_library_does() {
    let (mut same, mut both_refuse, mut faults) = (0, 0, Vec::new());
    for file in samples() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mpp = msp_xml::preview(Format::Mpp, std::fs::read(&file).unwrap(), context());
        let Ok(xml) = std::fs::read(file.with_extension("xml")) else { faults.push(format!("{name}: no XML beside it; SAM: {}", mpp.err().unwrap_or("reads it".into()))); continue };
        // The original writes "project.xml" for the name and nothing for hours the file does not say; SAM has the name and the usual hours.
        let mut xml = String::from_utf8(xml).unwrap();
        if let Ok(a) = &mpp {
            let name = a.document.name.replace('&', "&amp;").replace('<', "&lt;");
            xml = xml.replacen("<Name>project.xml</Name>", &format!("<Name>{name}</Name>"), 1);
        }
        // It writes this flag straight; that program itself, and SAM, write 0 for "always honor constraint dates" (seen in Microsoft Project 2024).
        xml = if xml.contains("<HonorConstraints>1<") { xml.replacen("<HonorConstraints>1<", "<HonorConstraints>0<", 1) } else { xml.replacen("<HonorConstraints>0<", "<HonorConstraints>1<", 1) };
        for (field, usual) in [("MinutesPerDay", 480), ("MinutesPerWeek", 2400), ("DaysPerMonth", 20)] {
            xml = xml.replacen(&format!("<{field}>0</{field}>"), &format!("<{field}>{usual}</{field}>"), 1);
        }
        match (mpp, msp_xml::preview(Format::Xml, xml.into_bytes(), context())) {
            (Ok(a), Ok(b)) => {
                let kept = a.document.source_xer.as_ref().map(|x| x.bytes.clone()).unwrap_or_default();
                let (a, b) = (parts(&a), parts(&b));
                let different: Vec<String> = a.iter().filter(|(k, v)| b[*k] != **v).map(|(k, v)| {
                    let at = v.lines().zip(b[k].lines()).find(|(x, y)| x != y).map_or_else(|| "length".to_owned(), |(x, y)| format!("{} / {}", x.trim(), y.trim()));
                    format!("{k}: {at}")
                }).collect();
                // What SAM read it as, to look at a difference: the project's kept XML, still packed.
                if let (false, Some(to)) = (different.is_empty(), std::env::var_os("SAM_MPP_DUMP")) {
                    std::fs::write(PathBuf::from(to).join(&name), &kept).unwrap();
                }
                if different.is_empty() { same += 1; } else { faults.push(format!("{name}: {}", different.join(" | "))); }
            }
            (Err(a), Err(b)) if a.split(' ').take(4).eq(b.split(' ').take(4)) => both_refuse += 1,
            (Err(a), Err(b)) => faults.push(format!("{name}: both refuse, SAM: {a} / the XML: {b}")),
            (Err(a), Ok(_)) => faults.push(format!("{name}: only the XML comes in: {a}")),
            (Ok(_), Err(b)) => faults.push(format!("{name}: only the .mpp comes in: {b}")),
        }
    }
    // Known, and SAM's reading is the closer one: a rate with all its digits where the original rounds to four, a comma in a resource's name
    // that the original turns into a semicolon, a resource that has a base calendar for itself, which the original wraps in another, and a
    // task whose work pauses (the split tasks of mpp12splittask, seen in Microsoft Project 2024), which the original's XML leaves out.
    let known = |fault: &String| fault.contains("\"overtime\": \"0.040865\"") || fault.contains("MUNCK 7,5 TON") || fault.contains("Budget Work Resource") || fault.contains("pause of task") || fault.contains("\"id\": \"Resource Two\"") || fault.contains("locked with a password");
    let unknown: Vec<&String> = faults.iter().filter(|fault| !known(fault)).collect();
    assert!(unknown.is_empty(), "{unknown:#?}");
    println!("same {same}, both refuse {both_refuse}, different {}", faults.len());
    for fault in &faults { println!("  {fault}"); }
}

/// Files cut short or with bytes changed: refused in words or read, never a stop. In the browser a stop would end SAM.
#[test]
fn a_damaged_sample_is_refused_or_read() {
    let stops = std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::<String, usize>::new()));
    let seen = stops.clone();
    std::panic::set_hook(Box::new(move |info| {
        *seen.lock().unwrap().entry(info.location().map(ToString::to_string).unwrap_or_default()).or_default() += 1;
    }));
    let mut runs = 0;
    for (n, file) in samples().iter().enumerate().filter(|(n, _)| n % 6 == 0) {
        let whole = std::fs::read(file).unwrap();
        let mut seed = n as u64 + 1;
        let mut next = |below: usize| { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (seed >> 33) as usize % below.max(1) };
        for round in 0..12 {
            let mut bytes = whole.clone();
            if round % 4 == 0 { bytes.truncate(512 + next(whole.len())); } else { for _ in 0..(1 << (round % 5 * 2)) { let at = 512 + next(bytes.len().saturating_sub(512)); if let Some(b) = bytes.get_mut(at) { *b = next(256) as u8; } } }
            let _ = msp_xml::preview(Format::Mpp, bytes, context());
            runs += 1;
        }
    }
    let _ = std::panic::take_hook();
    println!("{runs} damaged files; stops inside the reader, by place: {:#?}", stops.lock().unwrap());
    assert!(stops.lock().unwrap().is_empty());
}
