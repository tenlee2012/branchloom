use super::*;
use crate::{
    application::ApplicationService,
    core::project::NewProject,
    project_format::{ProjectTree, PROJECT_COLLECTIONS},
};
use plan::{
    Appendix, AssociationDisplay, AssociationMode, Chapter, Chart, ChartLayout, ColorMode, Format,
    Illustration, Paper, Scope, ScopeMode,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

fn id(number: usize) -> String {
    Uuid::from_u128(number as u128 + 1).to_string()
}
fn plan(format: Format) -> PublicationPlan {
    PublicationPlan {id:id(900_001),name:"测试编印方案".into(),format,title:"林氏测试族谱".into(),subtitle:"虚构资料 · 排版验收".into(),editor:"测试编修组".into(),edition:"校对本".into(),date:"2026 年秋".into(),preface:"本谱全部使用虚构人物。编印校对：简繁汉字、标点（括号）、《书名》、English 2026。\n资料中的不确定日期与关系按原貌保留。".into(),
        scope:Scope{mode:ScopeMode::All,roots:vec![],generations:None,start_generation:1,partners:true,parent_types:vec!["biological".into(),"adoptive".into(),"step".into(),"guardian".into()],association_mode:AssociationMode::None,custom_relation_type_ids:vec![],exclude:vec![]},
        chapters:vec![Chapter::Cover,Chapter::Preface,Chapter::Contents,Chapter::Tree,Chapter::Biographies,Chapter::Events,Chapter::Sources,Chapter::Appendices,Chapter::Index],
        fields:["names","status","dates","places","biography","relationships","careers","titles","photos","citations"].into_iter().map(String::from).collect(),
        paper:Paper{width_mm:210.0,height_mm:297.0,margin_mm:18.0,gutter_mm:8.0,font_size:if format==Format::Traditional{14.0}else{12.0},duplex:true},
        chart:Chart{tiled:true,font_size:10.0,overlap_mm:5.0,layout:ChartLayout::Generations,association_display:AssociationDisplay::LinesAndCards,association_line_type_ids:vec![],color_mode:ColorMode::Grayscale,show_edge_labels:true},cover_attachment_id:None,images:vec![],appendices:vec![],
    }
}

fn fixture(count: usize) -> ProjectData {
    let project_id = id(900_000);
    let mut data = ProjectData {
        project: json!({"id":project_id,"name":"林氏测试项目","description":"仅包含虚构资料","createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","backupSchedule":"off"}),
        collections: PROJECT_COLLECTIONS
            .iter()
            .map(|(name, _, _)| (name.to_string(), vec![]))
            .collect(),
    };
    for i in 0..count {
        data.collections.get_mut("people").unwrap().push(json!({"id":id(i),"projectId":project_id,"names":[{"value":format!("林测试{:05}",i),"type":"personal","primary":true},{"value":format!("思齐{:05}",i),"type":"courtesy","primary":false}],"sex":if i%2==0{"female"}else{"male"},"status":"unknown","birth":{"display":"约 1900 年","precision":"about","start":"1900-01-01"},"birthPlaceId":id(900_010),"biography":"此人为虚构的校对样本。曾从事地方教育与档案整理，资料中保留不同年代的称谓和模糊日期。姓名、照片、经历都用于检验分页，并非真实人物传记。\n繁體校對：家譜、親屬、傳記。混排 English 2026；标点《书名》（说明）。","notes":"不应默认入册的备注","updatedAt":"2026-01-01T00:00:00Z"}));
        if i > 0 && i + 1 < count {
            let parent = if count < 100 {
                (i - 1) / 3
            } else if i < count * 4 / 10 {
                0
            } else if i < count * 7 / 10 {
                i - 1
            } else {
                (i / 12) * 12
            };
            data.collections.get_mut("relationships").unwrap().push(json!({"id":id(100_000+i),"projectId":project_id,"category":"parent","type":(["biological","adoptive","step","guardian"][i%4]),"fromPersonId":id(parent),"toPersonId":id(i),"notes":"","sourceIds":[]}));
        }
        if i % 50 == 0 {
            data.collections.get_mut("careers").unwrap().push(json!({"id":id(200_000+i),"projectId":project_id,"personId":id(i),"category":"employment","positionTitle":"教师","organizationId":id(900_011),"status":"former","description":"地方教育与文献整理。","notes":"","sourceIds":[id(900_012)]}));
            data.collections.get_mut("citations").unwrap().push(json!({"id":id(300_000+i),"projectId":project_id,"sourceId":id(900_012),"targetType":"person","targetId":id(i),"locator":"原书第 12 页","excerpt":"据测试手稿记载。","notes":""}));
        }
        if i % 100 == 0 {
            data.collections.get_mut("events").unwrap().push(json!({"id":id(400_000+i),"projectId":project_id,"type":"other","title":"整理家族档案","date":{"display":"约 1950 年","start":"1950-01-01","precision":"about"},"participantIds":[id(i)],"sourceIds":[id(900_012)],"notes":"虚构事件，用于检验时间线分页。"}));
        }
    }
    data.collections.get_mut("places").unwrap().push(
        json!({"id":id(900_010),"projectId":project_id,"name":"测试村","aliases":[],"notes":""}),
    );
    data.collections.get_mut("organizations").unwrap().push(json!({"id":id(900_011),"projectId":project_id,"name":"测试学校","type":"education","aliases":[],"notes":"","sourceIds":[]}));
    data.collections.get_mut("sources").unwrap().push(json!({"id":id(900_012),"projectId":project_id,"title":"测试手稿","type":"book","author":"虚构编者","repository":"测试档案室","notes":"非真实史料"}));
    data
}

fn job() -> Job {
    Job {
        project_id: id(900_000),
        cancel: AtomicBool::new(false),
        status: Mutex::new(Status {
            state: "running".into(),
            stage: "".into(),
            completed: 0,
            total: 0,
            revision: 1,
            pages: 0,
            bytes: 0,
            error: None,
        }),
        report: Mutex::new(None),
        directory: tempfile::tempdir().unwrap(),
    }
}

// A real two-page source with rotated/differently sized pages and a document-level action.
// Import must preserve the pages' appearance without carrying over the action.
fn source_pdf() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /OpenAction 8 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << /Font << /F1 7 0 R >> >> /Contents 4 0 R >>".to_string(),
        pdf_stream("BT /F1 20 Tf 20 150 Td (Source page ONE) Tj ET"),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 200] /Rotate 90 /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>".to_string(),
        pdf_stream("BT /F1 20 Tf 20 90 Td (Source page TWO) Tj ET"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        r"<< /S /JavaScript /JS (app.alert\(test\)) >>".to_string(),
    ];
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (i, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
    }
    let start = bytes.len();
    bytes.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets.into_iter().skip(1) {
        bytes.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    bytes.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    bytes
}
fn pdf_stream(value: &str) -> String {
    format!("<< /Length {} >>\nstream\n{value}\nendstream", value.len())
}

fn add_asset(
    data: &mut ProjectData,
    paths: &mut BTreeMap<String, PathBuf>,
    directory: &Path,
    number: usize,
    name: &str,
    mime: &str,
    bytes: Vec<u8>,
) -> String {
    let id = id(number);
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let path = directory.join(&hash);
    fs::write(&path, &bytes).unwrap();
    paths.insert(id.clone(), path);
    data.collections.get_mut("attachments").unwrap().push(json!({"id":id,"projectId":data.project["id"],"name":name,"mimeType":mime,"size":bytes.len(),"contentHash":hash,"missing":false}));
    id
}

fn media(
    data: &mut ProjectData,
    plan: &mut PublicationPlan,
    directory: &Path,
) -> BTreeMap<String, PathBuf> {
    let mut paths = BTreeMap::new();
    let mut bytes = std::io::Cursor::new(Vec::new());
    let photo = image::RgbImage::from_fn(320, 480, |x, y| {
        image::Rgb([(x % 255) as u8, (y % 255) as u8, 180])
    });
    image::DynamicImage::ImageRgb8(photo)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let image = add_asset(
        data,
        &mut paths,
        directory,
        900_030,
        "比例测试图片.png",
        "image/png",
        bytes.into_inner(),
    );
    plan.cover_attachment_id = Some(image.clone());
    let photo_people: Vec<_> = data.collections["people"]
        .iter()
        .step_by(100)
        .map(|person| person["id"].as_str().unwrap().to_owned())
        .collect();
    let distinct_photos = photo_people.len() > 1;
    for (index, person_id) in photo_people.into_iter().enumerate() {
        let photo_id = if distinct_photos {
            let texture = image::RgbImage::from_fn(600, 900, |x, y| {
                image::Rgb([
                    ((x + index as u32 * 17) % 255) as u8,
                    ((y + index as u32 * 31) % 255) as u8,
                    ((x / 7 + y / 5 + index as u32 * 13) % 255) as u8,
                ])
            });
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(texture)
                .write_to(&mut bytes, image::ImageFormat::Jpeg)
                .unwrap();
            add_asset(
                data,
                &mut paths,
                directory,
                910_000 + index,
                &format!("虚构照片{index}.jpg"),
                "image/jpeg",
                bytes.into_inner(),
            )
        } else {
            image.clone()
        };
        plan.images.push(Illustration {
            attachment_id: photo_id,
            person_id: Some(person_id),
            caption: "竖幅图片应保持 2:3 比例。".into(),
        });
    }
    let pdf = add_asset(
        data,
        &mut paths,
        directory,
        900_031,
        "附录测试.pdf",
        "application/pdf",
        source_pdf(),
    );
    plan.appendices = vec![Appendix {
        attachment_id: pdf,
        pages: "2,1,2".into(),
    }];
    paths
}

#[test]
fn pages_preserve_order_and_reject_invalid_or_excessive_ranges() {
    assert_eq!(plan::parse_pages("3,1-2,3", 3).unwrap(), vec![2, 0, 1, 2]);
    for text in [
        "",
        "0",
        "3-2",
        "1-",
        "1,",
        "1-10001",
        "999999999999999999999",
    ] {
        assert!(plan::parse_pages(text, 3).is_err(), "{text}");
    }
}

#[test]
fn photo_orientation_is_applied_and_jpeg_stays_compressed() {
    let directory = tempfile::tempdir().unwrap();
    let mut data = fixture(3);
    let mut plan = plan(Format::Modern);
    let mut paths = BTreeMap::new();
    let image = add_asset(
        &mut data,
        &mut paths,
        directory.path(),
        900_030,
        "旋转照片.jpg",
        "image/jpeg",
        include_bytes!("fixtures/orientation-6.jpg").to_vec(),
    );
    plan.cover_attachment_id = Some(image.clone());
    let selection = selection::select(&data, &plan).unwrap();
    let assets = render::prepare(&data, &plan, &selection, &paths, &job()).unwrap();
    assert_eq!(assets.image_sizes[&image], (90.0, 60.0));
    let (bytes, _) = render::generate(&data, &plan, &paths, &job()).unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("/DCTDecode"));
}

#[test]
fn selection_is_complete_deterministic_and_handles_cycles_and_direct_partners() {
    let mut data = fixture(20);
    let p = plan(Format::Modern);
    data.collections.get_mut("relationships").unwrap().extend([
        json!({"id":id(500_000),"fromPersonId":id(0),"toPersonId":id(0),"category":"parent","type":"guardian"}),
        json!({"id":id(500_001),"fromPersonId":id(0),"toPersonId":id(18),"category":"partner","type":"married"}),
        json!({"id":id(500_002),"fromPersonId":id(18),"toPersonId":id(19),"category":"partner","type":"divorced"}),
    ]);
    let all = selection::select(&data, &p).unwrap();
    assert_eq!(all.entries.len(), 20);
    assert!(!all.issues.is_empty());
    let mut p = p;
    p.scope.mode = ScopeMode::Descendants;
    p.scope.roots = vec![id(0)];
    p.scope.generations = Some(1);
    let selected = selection::select(&data, &p).unwrap();
    assert_eq!(selected.entries.len(), 2);
    assert!(selected.entries.iter().all(|p| p.id != id(19)));
    p.scope.exclude = vec![id(18)];
    assert_eq!(selection::select(&data, &p).unwrap().entries.len(), 1);
    let mut reversed = data.clone();
    for values in reversed.collections.values_mut() {
        values.reverse();
    }
    assert_eq!(
        serde_json::to_value(selection::select(&data, &p).unwrap().entries).unwrap(),
        serde_json::to_value(selection::select(&reversed, &p).unwrap().entries).unwrap()
    );
    p.scope.mode = ScopeMode::All;
    p.scope.exclude.clear();
    assert_eq!(
        selection::select(&data, &p).unwrap().relationships,
        selection::select(&reversed, &p).unwrap().relationships
    );
}

#[test]
fn actual_pdfs_cover_all_formats_media_links_and_appendix_order() {
    for format in [Format::Modern, Format::Traditional, Format::Chart] {
        let directory = tempfile::tempdir().unwrap();
        let mut data = fixture(18);
        let mut plan = plan(format);
        let assets = media(&mut data, &mut plan, directory.path());
        let before = data.clone();
        let (bytes, report) = render::generate(&data, &plan, &assets, &job()).unwrap();
        assert_eq!(data, before);
        assert_eq!(report.people, 18);
        assert!(report.entries.iter().all(|entry| entry.page.is_some()));
        let pdf = inspect_pdf(bytes.clone()).unwrap();
        assert_eq!(pdf.pages().len(), report.pages);
        assert!(report.pages > 3);
        let raw = String::from_utf8_lossy(&bytes);
        assert!(raw.contains("/ToUnicode"));
        assert!(raw.contains("/FontFile3"));
        assert!(raw.contains("/Subtype /Link") || raw.contains("/Subtype/Link"));
        assert!(!raw.contains("/JavaScript"));
        assert!(!raw.contains("/OpenAction"));
        let (_, again) = render::generate(&data, &plan, &assets, &job()).unwrap();
        assert_eq!(report.pages, again.pages);
        assert_eq!(
            serde_json::to_value(&report.entries).unwrap(),
            serde_json::to_value(&again.entries).unwrap()
        );
        if let Ok(output) = std::env::var("BRANCHLOOM_PUBLICATION_SAMPLES_DIR") {
            let output = Path::new(&output);
            assert!(output.is_absolute());
            fs::create_dir_all(output).unwrap();
            fs::write(output.join(format!("{format:?}.pdf")), bytes).unwrap();
            fs::write(
                output.join(format!("{format:?}.json")),
                serde_json::to_vec_pretty(&report).unwrap(),
            )
            .unwrap();
        }
    }
}

#[test]
fn isolated_people_do_not_inherit_a_generation_from_a_partner() {
    let mut data = fixture(5);
    data.collections.get_mut("relationships").unwrap().push(json!({"id":id(800_000),"fromPersonId":id(2),"toPersonId":id(4),"category":"partner","type":"married"}));
    let mut p = plan(Format::Modern);
    let selection = selection::select(&data, &p).unwrap();
    assert_eq!(
        selection
            .entries
            .iter()
            .find(|e| e.id == id(4))
            .unwrap()
            .generation,
        None
    );
    assert!(selection
        .issues
        .iter()
        .any(|issue| issue.target_id == id(4) && issue.code == "generation-unknown"));
    p.scope.roots = vec![id(4)];
    p.scope.start_generation = 9;
    assert_eq!(
        selection::select(&data, &p)
            .unwrap()
            .entries
            .iter()
            .find(|e| e.id == id(4))
            .unwrap()
            .generation,
        Some(9)
    );
}

#[test]
fn appendix_chapter_starts_on_an_imported_page_without_a_blank_title_sheet() {
    let font = typography::Typography::new().unwrap();
    let refs = BTreeMap::new();
    for format in [Format::Modern, Format::Traditional] {
        let directory = tempfile::tempdir().unwrap();
        let mut data = fixture(3);
        let mut p = plan(format);
        let paths = media(&mut data, &mut p, directory.path());
        p.chapters = vec![Chapter::Appendices];
        let selection = selection::select(&data, &p).unwrap();
        let work = job();
        let assets = render::prepare(&data, &p, &selection, &paths, &work).unwrap();
        let book = layout::book(&data, &p, &selection, &assets, &font, &refs, &work).unwrap();
        assert_eq!(book.pages.len(), 3);
        assert_eq!(book.anchors[&layout::chapter_key(Chapter::Appendices)], 1);
        for (page, index) in book.pages.iter().zip([1, 0, 1]) {
            assert!(page
                .ops
                .iter()
                .any(|op| matches!(op,layout::Draw::Pdf{index:i,..} if *i==index)));
        }
    }
}

#[test]
fn printed_records_omit_empty_chapters_keep_context_and_sort_bounded_dates() {
    use layout::Draw;
    let mut data = fixture(5);
    data.collections.get_mut("events").unwrap().clear();
    for (i, display, start, end) in [
        (0, "2015年", "2015", "2015"),
        (1, "2012年以前", "", "2012"),
        (2, "日期待考", "", ""),
    ] {
        data.collections.get_mut("events").unwrap().push(json!({"id":id(810_000+i),"title":format!("校对事件{i}"),"date":{"display":display,"start":start,"end":end},"participantIds":[id(0)],"sourceIds":[id(900_012)],"notes":format!("事件正文{i}")}));
    }
    let font = typography::Typography::new().unwrap();
    let assets = render::Assets::default();
    let refs = BTreeMap::new();
    for format in [Format::Modern, Format::Traditional] {
        let mut p = plan(format);
        p.preface.clear();
        p.paper.height_mm = 180.0;
        let selection = selection::select(&data, &p).unwrap();
        let work = job();
        let book = layout::book(&data, &p, &selection, &assets, &font, &refs, &work).unwrap();
        assert!(!book
            .anchors
            .contains_key(&layout::chapter_key(Chapter::Preface)));
        assert!(!book
            .anchors
            .contains_key(&layout::chapter_key(Chapter::Appendices)));
        let texts: Vec<String> = book
            .pages
            .iter()
            .map(|p| {
                p.ops
                    .iter()
                    .filter_map(|op| match op {
                        Draw::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("")
            })
            .collect();
        let all = texts.join("");
        assert!(all.find("校对事件1").unwrap() < all.find("校对事件0").unwrap());
        assert!(all.find("校对事件0").unwrap() < all.find("校对事件2").unwrap());
        for i in 0..3 {
            let page = texts
                .iter()
                .find(|s| s.contains(&format!("校对事件{i}")))
                .unwrap();
            assert!(
                page.contains(&format!("事件正文{i}")),
                "short events must remain intact"
            );
        }
        assert!(all.contains("来源：《测试手稿》"));
        for entry in selection.entries {
            assert!(texts[book.anchors[&entry.id] - 1]
                .contains(&format!("【{}】{}", entry.number, entry.name)));
        }
        p.chapters = vec![Chapter::Preface, Chapter::Appendices];
        assert!(layout::book(
            &data,
            &p,
            &selection::select(&data, &p).unwrap(),
            &assets,
            &font,
            &refs,
            &work
        )
        .is_err());
    }
}

#[test]
fn tiled_charts_never_cut_person_cards_at_page_boundaries() {
    use layout::Draw;
    let mut data = fixture(70);
    // More relationships than a single card can hold must flow into labelled continuation cards.
    for i in 1..50 {
        data.collections.get_mut("relationships").unwrap().push(json!({"id":id(820_000+i),"fromPersonId":id(i),"toPersonId":id(69),"category":"parent","type":"guardian"}));
    }
    let font = typography::Typography::new().unwrap();
    let mut p = plan(Format::Chart);
    p.paper.width_mm = 160.0;
    p.paper.height_mm = 220.0;
    let selection = selection::select(&data, &p).unwrap();
    let refs = BTreeMap::new();
    let mut book = layout::Layout::new(&p, &font, &refs);
    book.chapter(Chapter::Tree);
    charts::draw(&mut book, &selection, &job(), true).unwrap();
    let mut cards = 0;
    for sheet in book.pages {
        let mut clip = None;
        for op in sheet.ops {
            match op {
                Draw::ClipStart {
                    x,
                    y,
                    width,
                    height,
                } => clip = Some((x, y, width, height)),
                Draw::Rect {
                    x,
                    y,
                    width,
                    height,
                } => {
                    let (cx, cy, cw, ch) = clip.unwrap();
                    assert!(
                        x >= cx - 0.01
                            && y >= cy - 0.01
                            && x + width <= cx + cw + 0.01
                            && y + height <= cy + ch + 0.01,
                        "card must fit entirely within its sheet"
                    );
                    cards += 1;
                }
                _ => {}
            }
        }
    }
    assert!(
        cards > selection.entries.len(),
        "long cards are continued with context"
    );
}

#[test]
fn missing_glyph_assets_cancellation_and_oversized_single_chart_fail_explicitly() {
    let mut data = fixture(4);
    let plan = plan(Format::Modern);
    data.collections.get_mut("people").unwrap()[0]["biography"] = json!("缺字检验\u{10ffff}");
    assert!(render::generate(&data, &plan, &BTreeMap::new(), &job())
        .unwrap_err()
        .to_string()
        .contains("缺少字符"));
    let data = fixture(4);
    let cancelled = job();
    cancelled.cancel.store(true, Ordering::Relaxed);
    assert!(render::generate(&data, &plan, &BTreeMap::new(), &cancelled).is_err());
    let mut plan = plan;
    plan.cover_attachment_id = Some(id(4444));
    assert!(render::generate(&data, &plan, &BTreeMap::new(), &job()).is_err());
    assert!(inspect_pdf(b"not a pdf".to_vec()).is_err());
    for encrypted in [
        include_bytes!("fixtures/encrypted-password.pdf").as_slice(),
        include_bytes!("fixtures/encrypted-empty.pdf").as_slice(),
    ] {
        assert!(inspect_pdf(encrypted.to_vec())
            .err()
            .unwrap()
            .to_string()
            .contains("加密"));
    }
    plan.format = Format::Chart;
    plan.chart.tiled = false;
    let (_, report) = render::generate(&data, &plan, &BTreeMap::new(), &job()).unwrap();
    assert_eq!(report.pages, 1);
    assert!(
        render::generate(&fixture(1000), &plan, &BTreeMap::new(), &job())
            .unwrap_err()
            .to_string()
            .contains("单页挂图超过")
    );
}

#[test]
fn long_cover_caption_and_small_paper_keep_text_and_media_inside_pages() {
    use layout::Draw;
    let data = fixture(3);
    let font = typography::Typography::new().unwrap();
    for format in [Format::Modern, Format::Traditional] {
        let mut plan = plan(format);
        plan.paper.width_mm = 120.0;
        plan.paper.height_mm = 180.0;
        plan.title = "长标题测试".repeat(70);
        plan.cover_attachment_id = Some(id(900_030));
        plan.chapters = vec![Chapter::Cover, Chapter::Biographies, Chapter::Appendices];
        let mut assets = render::Assets::default();
        assets.image_sizes.insert(id(900_030), (320.0, 480.0));
        let caption = "完整图注需要分页而不能被图片遮住。".repeat(100);
        assets.plates.push((id(900_030), caption.clone()));
        let selection = selection::select(&data, &plan).unwrap();
        let refs = BTreeMap::new();
        let job = job();
        let book = layout::book(&data, &plan, &selection, &assets, &font, &refs, &job).unwrap();
        let mut all_text = String::new();
        for sheet in &book.pages {
            for op in &sheet.ops {
                match op {
                    Draw::Image {
                        x,
                        y,
                        width,
                        height,
                        ..
                    }
                    | Draw::Pdf {
                        x,
                        y,
                        width,
                        height,
                        ..
                    } => {
                        assert!(*width > 0.0 && *height > 0.0);
                        assert!(
                            *x >= 0.0
                                && *y >= 0.0
                                && x + width <= sheet.width
                                && y + height <= sheet.height
                        );
                    }
                    Draw::Text {
                        text,
                        x,
                        y,
                        size,
                        vertical,
                        ..
                    } => {
                        all_text.push_str(text);
                        assert!(*x >= 0.0 && *y >= *size, "{text}");
                        let (width, height) = if *vertical {
                            (
                                *size,
                                (text.chars().count().saturating_sub(1)) as f32 * size,
                            )
                        } else {
                            (font.width(text, *size), 0.0)
                        };
                        assert!(
                            x + width <= sheet.width && y + height <= sheet.height,
                            "{text}"
                        );
                    }
                    _ => {}
                }
            }
        }
        assert!(all_text.contains(&caption));
        assert!(all_text.contains(&plan.title));
    }
}

#[test]
fn plans_survive_upgrade_archive_roundtrip_and_revision_conflicts() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.sqlite3");
    let mut service = ApplicationService::open(&path).unwrap();
    let project_id = id(900_000);
    service
        .create_project_with_id(
            project_id.clone(),
            NewProject {
                name: "测试项目".into(),
                description: String::new(),
            },
        )
        .unwrap();
    let revision = service.data_revision().unwrap();
    let plan = plan(Format::Traditional);
    service.publication_request(serde_json::from_value(json!({"operation":"savePlan","projectId":project_id,"plan":plan,"expectedRevision":revision})).unwrap()).unwrap();
    let conflict=service.publication_request(serde_json::from_value(json!({"operation":"deletePlan","projectId":project_id,"planId":plan.id,"expectedRevision":revision})).unwrap());
    assert!(conflict.is_err());
    assert_eq!(
        service
            .get_project(&project_id)
            .unwrap()
            .publication_plans
            .len(),
        1
    );
    let tree = service.export_project_tree(&project_id).unwrap();
    let exported = tree.parse_project_data().unwrap();
    assert_eq!(exported.project["publicationPlans"][0]["id"], plan.id);
    let archive = directory.path().join("with-plans.blp");
    service
        .export_project_archive(&project_id, &archive)
        .unwrap();
    let mut imported = ApplicationService::open(directory.path().join("imported.sqlite3")).unwrap();
    imported.import_project_archive(&archive, false).unwrap();
    assert_eq!(
        imported.get_project(&project_id).unwrap().publication_plans,
        service.get_project(&project_id).unwrap().publication_plans
    );
    drop(service);
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute("DROP TABLE relation_types", []).unwrap();
    connection.pragma_update(None, "user_version", 5).unwrap();
    drop(connection);
    let service = ApplicationService::open(&path).unwrap();
    assert_eq!(
        service.schema_version().unwrap(),
        crate::application::SCHEMA_VERSION
    );
    assert_eq!(
        service
            .get_project(&project_id)
            .unwrap()
            .publication_plans
            .len(),
        1
    );
    let tree = ProjectTree::new(tree.into_files()).unwrap();
    assert_eq!(tree.parse_project_data().unwrap(), exported);
}

#[test]
fn jobs_enforce_project_revision_ranges_and_preserve_existing_files() {
    let mut manager = Publications::default();
    let result = manager
        .start(
            id(900_000),
            9,
            plan(Format::Modern),
            fixture(4),
            BTreeMap::new(),
        )
        .unwrap();
    let job_id = result["jobId"].as_str().unwrap();
    let request = |operation: &str| {
        serde_json::from_value::<Request>(
            json!({"operation":operation,"projectId":id(900_000),"jobId":job_id}),
        )
        .unwrap()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let status = manager.request(&request("status"), 9).unwrap();
        if status["state"] != "running" {
            assert_eq!(status["state"], "ready", "{status}");
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut wrong = request("status");
    wrong.project_id = id(900_099);
    assert!(manager.request(&wrong, 9).is_err());
    assert!(manager.request(&request("report"), 10).is_err());
    let mut read = request("read");
    read.offset = Some(0);
    read.length = Some(1_048_577);
    assert!(manager.request(&read, 9).is_err());
    read.length = Some(64);
    assert!(manager.request(&read, 9).unwrap()["data"]
        .as_str()
        .unwrap()
        .starts_with("JVBER"));
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("result.pdf");
    manager.save(&id(900_000), job_id, 9, &output).unwrap();
    let before = fs::read(&output).unwrap();
    assert!(manager.save(&id(900_000), job_id, 9, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), before);
    manager.invalidate(10);
    assert!(!manager.job(&id(900_000), job_id).unwrap().output().exists());
    let temporary = manager
        .job(&id(900_000), job_id)
        .unwrap()
        .directory
        .path()
        .to_owned();
    manager.request(&request("release"), 9).unwrap();
    assert!(!temporary.exists());
}

#[test]
fn releasing_a_running_job_cancels_and_removes_its_temporary_directory() {
    let mut manager = Publications::default();
    let result = manager
        .start(
            id(900_000),
            1,
            plan(Format::Traditional),
            fixture(10_000),
            BTreeMap::new(),
        )
        .unwrap();
    let id = result["jobId"].as_str().unwrap();
    let directory = manager
        .job(&self::id(900_000), id)
        .unwrap()
        .directory
        .path()
        .to_owned();
    let request = serde_json::from_value(
        json!({"operation":"release","projectId":self::id(900_000),"jobId":id}),
    )
    .unwrap();
    manager.request(&request, 1).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while directory.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "cancelled worker kept its temporary directory"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
#[ignore = "explicit 10000-person publication benchmark; writes only to an explicit temporary output directory"]
fn ten_thousand_people_complete_books_media_and_tiled_chart() {
    for (format, with_media) in [
        (Format::Modern, false),
        (Format::Modern, true),
        (Format::Traditional, false),
        (Format::Chart, false),
    ] {
        if std::env::var("BRANCHLOOM_PUBLICATION_BENCHMARK")
            .is_ok_and(|filter| filter != format!("{format:?}-{with_media}"))
        {
            continue;
        }
        let directory = tempfile::tempdir().unwrap();
        let mut data = fixture(10_000);
        let mut plan = plan(format);
        let assets = if with_media {
            media(&mut data, &mut plan, directory.path())
        } else {
            BTreeMap::new()
        };
        let start = std::time::Instant::now();
        let (bytes, report) = render::generate(&data, &plan, &assets, &job()).unwrap();
        assert_eq!(report.people, 10_000);
        assert_eq!(
            report
                .entries
                .iter()
                .map(|entry| &entry.id)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            10_000
        );
        assert_eq!(report.relationships, 9_998);
        assert_eq!(
            inspect_pdf(bytes.clone()).unwrap().pages().len(),
            report.pages
        );
        eprintln!("publication-benchmark format={format:?} media={with_media} people={} relationships={} pages={} elapsed_ms={} bytes={}",report.people,report.relationships,report.pages,start.elapsed().as_millis(),bytes.len());
        if let Ok(output) = std::env::var("BRANCHLOOM_PUBLICATION_SAMPLES_DIR") {
            let output = Path::new(&output);
            assert!(output.is_absolute());
            fs::create_dir_all(output).unwrap();
            fs::write(
                output.join(format!("10000-{format:?}-{with_media}.pdf")),
                bytes,
            )
            .unwrap();
        }
    }
}

fn empty_project_data(project_id: &str) -> ProjectData {
    let mut collections: BTreeMap<String, Vec<Value>> = PROJECT_COLLECTIONS
        .iter()
        .map(|(name, _, _)| (name.to_string(), vec![]))
        .collect();
    collections.entry("relationTypes".to_string()).or_default();
    ProjectData {
        project: json!({
            "id": project_id,
            "name": "关系网络测试项目",
            "description": "仅包含虚构资料",
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
            "backupSchedule": "off"
        }),
        collections,
    }
}

fn add_person(data: &mut ProjectData, project_id: &str, pid: &str, display_name: &str) {
    data.collections.get_mut("people").unwrap().push(json!({
        "id": pid,
        "projectId": project_id,
        "names": [{"value": display_name, "type": "personal", "primary": true}],
        "sex": "unknown",
        "status": "unknown",
        "biography": format!("{display_name}（虚构人物，用于第二阶段编印测试）。"),
        "notes": "",
        "updatedAt": "2026-01-01T00:00:00Z"
    }));
}

#[allow(clippy::too_many_arguments)]
fn add_relation_type(
    data: &mut ProjectData,
    project_id: &str,
    rt_id: &str,
    topology: &str,
    name: &str,
    direction: &str,
    from_role: &str,
    to_role: &str,
    line_style: &str,
    color_token: &str,
    sort_order: i32,
) {
    data.collections
        .entry("relationTypes".to_string())
        .or_default()
        .push(json!({
            "id": rt_id,
            "projectId": project_id,
            "topology": topology,
            "name": name,
            "direction": direction,
            "fromRole": from_role,
            "toRole": to_role,
            "lineStyle": line_style,
            "colorToken": color_token,
            "description": "",
            "sortOrder": sort_order,
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z"
        }));
}

fn dionysus_fixture() -> (ProjectData, BTreeMap<&'static str, String>) {
    let project_id = id(700_000);
    let mut data = empty_project_data(&project_id);
    let mut ids = BTreeMap::new();
    for (idx, (key, label)) in [
        ("zeus", "宙斯"),
        ("hera", "赫拉"),
        ("semele", "塞墨勒"),
        ("persephone", "珀耳塞福涅"),
        ("dionysus", "狄俄尼索斯"),
        ("cadmus", "卡德摩斯"),
        ("agave", "阿高厄"),
        ("pentheus", "彭透斯"),
        ("silenus", "西勒诺斯"),
        ("maenads", "迈那得斯"),
        ("outsider", "范围外秘密证人"),
    ]
    .into_iter()
    .enumerate()
    {
        let pid = id(700_100 + idx);
        add_person(&mut data, &project_id, &pid, label);
        ids.insert(key, pid);
    }

    // Custom RelationTypes across parent, partner, and association topologies
    let rt_rebirth = id(700_201);
    let rt_mentor = id(700_202);
    let rt_devotee = id(700_203);
    let rt_rival = id(700_204);
    let rt_avatar = id(700_205);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_rebirth,
        "parent",
        "二次孕育",
        "directed",
        "孕育者",
        "复生子",
        "long_dashed",
        "purple",
        5,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_mentor,
        "association",
        "师徒",
        "directed",
        "师父",
        "徒弟",
        "dash_dot",
        "amber",
        10,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_devotee,
        "association",
        "信徒",
        "directed",
        "神祇",
        "信徒",
        "dotted",
        "blue",
        20,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_rival,
        "association",
        "宿敌",
        "symmetric",
        "",
        "",
        "short_dashed",
        "red",
        30,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_avatar,
        "association",
        "化身",
        "directed",
        "本体",
        "化身",
        "solid",
        "teal",
        40,
    );
    ids.insert("rt_rebirth", rt_rebirth.clone());
    ids.insert("rt_mentor", rt_mentor.clone());
    ids.insert("rt_devotee", rt_devotee.clone());
    ids.insert("rt_rival", rt_rival.clone());
    ids.insert("rt_avatar", rt_avatar.clone());

    let src_bacchae = id(700_301);
    let src_orphic = id(700_302);
    data.collections.get_mut("sources").unwrap().extend([
        json!({"id": src_bacchae, "projectId": project_id, "title": "酒神的伴侣", "type": "book", "author": "欧里庇得斯", "notes": "虚构引用测试"}),
        json!({"id": src_orphic, "projectId": project_id, "title": "俄耳甫斯残篇", "type": "book", "author": "佚名", "notes": "异说来源测试"}),
    ]);

    let rel_mentor_id = id(700_420);
    let rel_rival_id = id(700_422);
    data.collections.get_mut("relationships").unwrap().extend([
        // Multi-partner Zeus (Hera, Semele, Persephone) + sibling/partner cycle
        json!({"id": id(700_401), "projectId": project_id, "category": "partner", "type": "married", "fromPersonId": ids["zeus"], "toPersonId": ids["hera"], "sourceIds": []}),
        json!({"id": id(700_402), "projectId": project_id, "category": "partner", "type": "partner", "fromPersonId": ids["zeus"], "toPersonId": ids["semele"], "sourceIds": []}),
        json!({"id": id(700_403), "projectId": project_id, "category": "partner", "type": "partner", "fromPersonId": ids["zeus"], "toPersonId": ids["persephone"], "certainty": "legendary", "tradition": "俄耳甫斯教传统", "sourceIds": [&src_orphic]}),
        // Custom parent & biological parent + legendary/disputed traditions
        json!({"id": id(700_404), "projectId": project_id, "category": "parent", "type": "custom", "relationTypeId": &rt_rebirth, "fromPersonId": ids["zeus"], "toPersonId": ids["dionysus"], "certainty": "legendary", "tradition": "古希腊狄俄尼索斯神话", "sourceIds": []}),
        json!({"id": id(700_405), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["semele"], "toPersonId": ids["dionysus"], "sourceIds": []}),
        json!({"id": id(700_406), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["persephone"], "toPersonId": ids["dionysus"], "certainty": "legendary", "tradition": "俄耳甫斯教传统", "sourceIds": [&src_orphic]}),
        // Theban royal line (Cadmus -> Semele & Agave -> Pentheus)
        json!({"id": id(700_407), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["cadmus"], "toPersonId": ids["semele"], "sourceIds": []}),
        json!({"id": id(700_408), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["cadmus"], "toPersonId": ids["agave"], "sourceIds": []}),
        json!({"id": id(700_409), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["agave"], "toPersonId": ids["pentheus"], "sourceIds": []}),
        // Kinship cycle: Zeus <-> Hera parent edge creating cycle/conflict
        json!({"id": id(700_410), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": ids["zeus"], "toPersonId": ids["persephone"], "sourceIds": []}),
        // Directed associations (mentor Silenus -> Dionysus, devotee Dionysus -> Maenads)
        json!({"id": &rel_mentor_id, "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_mentor, "fromPersonId": ids["silenus"], "toPersonId": ids["dionysus"], "certainty": "legendary", "tradition": "欧里庇得斯《酒神的伴侣》", "sourceIds": [&src_bacchae]}),
        json!({"id": id(700_421), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_devotee, "fromPersonId": ids["dionysus"], "toPersonId": ids["maenads"], "sourceIds": []}),
        // Symmetric rival between cousins Dionysus & Pentheus (plus a second kin/assoc coexistence)
        json!({"id": &rel_rival_id, "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_rival, "fromPersonId": ids["dionysus"], "toPersonId": ids["pentheus"], "certainty": "disputed", "tradition": "底比斯城邦悲剧", "sourceIds": []}),
        // Self-loop association (avatar)
        json!({"id": id(700_423), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_avatar, "fromPersonId": ids["dionysus"], "toPersonId": ids["dionysus"], "sourceIds": []}),
        // Association to an out-of-scope person (when excluded)
        json!({"id": id(700_424), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_devotee, "fromPersonId": ids["dionysus"], "toPersonId": ids["outsider"], "sourceIds": []}),
    ]);

    // Citation attached directly to an association relationship
    data.collections.get_mut("citations").unwrap().push(json!({
        "id": id(700_501),
        "projectId": project_id,
        "sourceId": &src_bacchae,
        "targetType": "relationship",
        "targetId": &rel_rival_id,
        "locator": "第 450-510 行",
        "excerpt": "狄俄尼索斯与彭透斯正面冲突。",
        "notes": ""
    }));

    (data, ids)
}

#[test]
fn legacy_1_1_0_plan_deserializes_with_defaults_and_rejects_invalid_relation_type_ids() {
    let legacy_json = json!({
        "id": id(900_001),
        "name": "旧版 1.1.0 方案",
        "format": "traditional",
        "title": "旧版族谱",
        "subtitle": "",
        "editor": "",
        "edition": "",
        "date": "",
        "preface": "",
        "scope": {
            "mode": "all",
            "roots": [],
            "generations": null,
            "startGeneration": 1,
            "partners": true,
            "parentTypes": ["biological", "adoptive", "step", "guardian"],
            "exclude": []
        },
        "chapters": ["tree", "biographies"],
        "fields": ["names", "relationships"],
        "paper": {
            "widthMm": 210.0,
            "heightMm": 297.0,
            "marginMm": 18.0,
            "gutterMm": 8.0,
            "fontSize": 14.0,
            "duplex": true
        },
        "chart": {
            "tiled": true,
            "fontSize": 10.0,
            "overlapMm": 5.0
        },
        "coverAttachmentId": null,
        "images": [],
        "appendices": []
    });
    let mut parsed: PublicationPlan = serde_json::from_value(legacy_json).unwrap();
    parsed.validate().unwrap();
    assert_eq!(parsed.scope.association_mode, AssociationMode::None);
    assert!(parsed.scope.custom_relation_type_ids.is_empty());
    assert_eq!(parsed.chart.layout, ChartLayout::Generations);
    assert_eq!(
        parsed.chart.association_display,
        AssociationDisplay::LinesAndCards
    );
    assert!(parsed.chart.association_line_type_ids.is_empty());
    assert_eq!(parsed.chart.color_mode, ColorMode::Grayscale);
    assert!(parsed.chart.show_edge_labels);

    // Format::Chart falls back biographiesOnly -> cardsOnly
    parsed.format = Format::Chart;
    parsed.chart.association_display = AssociationDisplay::BiographiesOnly;
    assert_eq!(
        parsed.effective_association_display(),
        AssociationDisplay::CardsOnly
    );

    // Missing relationTypeId in plan fails explicitly during selection
    let (data, _) = dionysus_fixture();
    parsed.scope.custom_relation_type_ids = vec![id(999_999)];
    let err = selection::select(&data, &parsed)
        .err()
        .expect("invalid relationTypeId should fail");
    assert!(err.to_string().contains("自定义关系类型已不存在"));
}

#[test]
fn association_selection_isolates_branches_and_handles_one_hop_before_exclude() {
    let project_id = id(710_000);
    let mut data = empty_project_data(&project_id);
    for (idx, label) in [
        "甲祖",
        "甲子",
        "乙祖",
        "乙子",
        "单支客卿",
        "跨支名士",
        "孤立游侠一",
        "孤立游侠二",
    ]
    .into_iter()
    .enumerate()
    {
        add_person(&mut data, &project_id, &id(710_001 + idx), label);
    }
    let rt_assoc = id(710_100);
    let rt_custom_parent = id(710_101);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_assoc,
        "association",
        "师徒",
        "directed",
        "师父",
        "徒弟",
        "dash_dot",
        "amber",
        1,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_custom_parent,
        "parent",
        "兼祧",
        "directed",
        "兼祧父",
        "兼祧子",
        "long_dashed",
        "blue",
        2,
    );
    data.collections.get_mut("relationships").unwrap().extend([
        // Branch 1: 710_001 -> 710_002 (custom parent)
        json!({"id": id(710_201), "projectId": project_id, "category": "parent", "type": "custom", "relationTypeId": &rt_custom_parent, "fromPersonId": id(710_001), "toPersonId": id(710_002), "sourceIds": []}),
        // Branch 2: 710_003 -> 710_004 (biological parent)
        json!({"id": id(710_202), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(710_003), "toPersonId": id(710_004), "sourceIds": []}),
        // Association linking Branch 1 and Branch 2 directly (must NOT merge branches!)
        json!({"id": id(710_203), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_assoc, "fromPersonId": id(710_002), "toPersonId": id(710_004), "sourceIds": []}),
        // Single-branch association-only node (710_005 -> 710_002)
        json!({"id": id(710_204), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_assoc, "fromPersonId": id(710_005), "toPersonId": id(710_002), "sourceIds": []}),
        // Cross-branch association-only node (710_006 -> 710_002 and 710_004)
        json!({"id": id(710_205), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_assoc, "fromPersonId": id(710_006), "toPersonId": id(710_002), "sourceIds": []}),
        json!({"id": id(710_206), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_assoc, "fromPersonId": id(710_006), "toPersonId": id(710_004), "sourceIds": []}),
        // Pure isolated association pair (710_007 <-> 710_008)
        json!({"id": id(710_207), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_assoc, "fromPersonId": id(710_007), "toPersonId": id(710_008), "sourceIds": []}),
    ]);

    // 1. associationMode = none -> zero association edges
    let mut p = plan(Format::Chart);
    p.scope.parent_types.push("custom".into());
    p.scope.association_mode = AssociationMode::None;
    let sel_none = selection::select(&data, &p).unwrap();
    assert!(sel_none
        .relationships
        .iter()
        .all(|r| r["category"] != "association"));

    // 2. associationMode = withinSelected (All) -> branches stay isolated, cross-branch/isolated go to trailing section
    p.scope.association_mode = AssociationMode::WithinSelected;
    let sel_all = selection::select(&data, &p).unwrap();
    let entry = |n: usize| {
        sel_all
            .entries
            .iter()
            .find(|e| e.id == id(n))
            .unwrap()
            .clone()
    };
    assert_eq!(entry(710_001).branch, entry(710_002).branch);
    assert_eq!(entry(710_003).branch, entry(710_004).branch);
    assert_ne!(
        entry(710_001).branch,
        entry(710_003).branch,
        "associations must never merge separate kin branches"
    );
    // Custom parent type participates in generation computation
    assert_eq!(entry(710_001).generation, Some(1));
    assert_eq!(entry(710_002).generation, Some(2));
    // Single-branch association node joins that kin branch with generation: None
    assert_eq!(entry(710_005).branch, entry(710_001).branch);
    assert_eq!(entry(710_005).generation, None);
    // Cross-branch & isolated association nodes go into trailing association_branch
    let assoc_branch = sel_all
        .association_branch
        .expect("trailing association section expected");
    assert_eq!(entry(710_006).branch, assoc_branch);
    assert_eq!(entry(710_007).branch, assoc_branch);
    assert_eq!(entry(710_008).branch, assoc_branch);
    assert!(sel_all
        .issues
        .iter()
        .any(|i| i.target_id == id(710_005) && i.code == "association-no-generation"));

    // 3. associationMode = oneHop expands 1 hop before applying exclude
    p.scope.mode = ScopeMode::Descendants;
    p.scope.roots = vec![id(710_001)];
    p.scope.generations = Some(2);
    p.scope.association_mode = AssociationMode::OneHop;
    let sel_hop = selection::select(&data, &p).unwrap();
    let hop_ids: BTreeSet<_> = sel_hop.entries.iter().map(|e| e.id.clone()).collect();
    assert!(hop_ids.contains(&id(710_001)));
    assert!(hop_ids.contains(&id(710_002)));
    assert!(hop_ids.contains(&id(710_004)));
    assert!(hop_ids.contains(&id(710_005)));
    assert!(hop_ids.contains(&id(710_006)));
    assert!(!hop_ids.contains(&id(710_007)));
    p.scope.exclude = vec![id(710_005)];
    let sel_excluded = selection::select(&data, &p).unwrap();
    assert!(sel_excluded.entries.iter().all(|e| e.id != id(710_005)));
}

#[test]
fn generations_chart_splits_more_than_six_undated_people_into_multi_column_grid() {
    use layout::Draw;
    let project_id = id(720_000);
    let mut data = empty_project_data(&project_id);
    add_person(&mut data, &project_id, &id(720_001), "宗主");
    add_person(&mut data, &project_id, &id(720_002), "嫡子");
    let rt_follower = id(720_100);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_follower,
        "association",
        "门客",
        "directed",
        "东家",
        "门客",
        "dotted",
        "teal",
        1,
    );
    data.collections
        .get_mut("relationships")
        .unwrap()
        .push(json!({
            "id": id(720_200),
            "projectId": project_id,
            "category": "parent",
            "type": "biological",
            "fromPersonId": id(720_001),
            "toPersonId": id(720_002),
            "sourceIds": []
        }));
    for i in 0..9 {
        let pid = id(720_010 + i);
        add_person(&mut data, &project_id, &pid, &format!("门客{i}"));
        data.collections
            .get_mut("relationships")
            .unwrap()
            .push(json!({
                "id": id(720_210 + i),
                "projectId": project_id,
                "category": "association",
                "type": "custom",
                "relationTypeId": &rt_follower,
                "fromPersonId": id(720_001),
                "toPersonId": pid,
                "sourceIds": []
            }));
    }

    let mut p = plan(Format::Chart);
    p.scope.association_mode = AssociationMode::WithinSelected;
    p.chart.layout = ChartLayout::Generations;
    p.chart.tiled = false;

    let selection = selection::select(&data, &p).unwrap();
    let font = typography::Typography::new().unwrap();
    let refs = BTreeMap::new();
    let mut book = layout::Layout::new(&p, &font, &refs);
    book.chapter(Chapter::Tree);
    charts::draw(&mut book, &selection, &job(), true).unwrap();

    let mut card_xs = BTreeSet::new();
    let mut texts = String::new();
    for sheet in &book.pages {
        for op in &sheet.ops {
            match op {
                Draw::Rect { x, .. } => {
                    card_xs.insert(x.round() as i32);
                }
                Draw::Text { text, .. } => texts.push_str(text),
                _ => {}
            }
        }
    }
    assert!(
        texts.contains("世代未定／关联人物"),
        "expected multi-column undated section label"
    );
    assert!(
        card_xs.len() >= 3,
        "9 undated people should span multiple columns, got {} columns",
        card_xs.len()
    );
}

#[test]
fn multi_edge_channel_separation_curves_arrows_edge_labels_and_dynamic_legend() {
    use layout::{DashPattern, Draw};
    let project_id = id(730_000);
    let mut data = empty_project_data(&project_id);
    for (idx, label) in ["甲一", "乙一", "乙二", "丙一"].into_iter().enumerate() {
        add_person(&mut data, &project_id, &id(730_001 + idx), label);
    }
    let rt_rival = id(730_101);
    let rt_mentor = id(730_102);
    let rt_card_only = id(730_103);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_rival,
        "association",
        "宿敌",
        "symmetric",
        "",
        "",
        "dash_dot",
        "red",
        10,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_mentor,
        "association",
        "师徒",
        "directed",
        "师父",
        "徒弟",
        "long_dashed",
        "blue",
        20,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_card_only,
        "association",
        "密友",
        "symmetric",
        "",
        "",
        "dotted",
        "green",
        30,
    );
    data.collections.get_mut("relationships").unwrap().extend([
        // Same pair (甲一 -> 乙一) has 3 simultaneous edges: parent + partner + association
        json!({"id": id(730_201), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(730_001), "toPersonId": id(730_002), "sourceIds": []}),
        json!({"id": id(730_202), "projectId": project_id, "category": "partner", "type": "married", "fromPersonId": id(730_001), "toPersonId": id(730_002), "sourceIds": []}),
        json!({"id": id(730_203), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_rival, "fromPersonId": id(730_001), "toPersonId": id(730_002), "sourceIds": []}),
        // Same column (乙一, 乙二 both gen 2): directed association must use Draw::Curve + Draw::ArrowHead
        json!({"id": id(730_204), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(730_001), "toPersonId": id(730_003), "sourceIds": []}),
        json!({"id": id(730_205), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_mentor, "fromPersonId": id(730_002), "toPersonId": id(730_003), "sourceIds": []}),
        // Self-loop on 甲一
        json!({"id": id(730_206), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_mentor, "fromPersonId": id(730_001), "toPersonId": id(730_001), "sourceIds": []}),
        // Card-only association (excluded from associationLineTypeIds)
        json!({"id": id(730_207), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_card_only, "fromPersonId": id(730_002), "toPersonId": id(730_004), "sourceIds": []}),
        json!({"id": id(730_208), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(730_002), "toPersonId": id(730_004), "sourceIds": []}),
    ]);

    let mut p = plan(Format::Chart);
    p.scope.association_mode = AssociationMode::WithinSelected;
    p.chart.tiled = false;
    p.chart.association_display = AssociationDisplay::LinesAndCards;
    p.chart.association_line_type_ids = vec![rt_rival.clone(), rt_mentor.clone()];
    p.chart.color_mode = ColorMode::Color;
    p.chart.show_edge_labels = true;

    let selection = selection::select(&data, &p).unwrap();
    let font = typography::Typography::new().unwrap();
    let refs = BTreeMap::new();
    let mut book = layout::Layout::new(&p, &font, &refs);
    book.chapter(Chapter::Tree);
    charts::draw(&mut book, &selection, &job(), true).unwrap();

    let ops = &book.pages[0].ops;
    let mut vertical_xs: Vec<f32> = Vec::new();
    let mut curve_count = 0usize;
    let mut arrow_count = 0usize;
    let mut dash_dot_found = false;
    let mut card_rects: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut label_rects: Vec<(f32, f32, f32, f32)> = Vec::new();
    let mut texts = String::new();
    let mut in_clip = false;
    for op in ops {
        match op {
            Draw::ClipStart { .. } => in_clip = true,
            Draw::ClipEnd => in_clip = false,
            Draw::Line {
                x,
                y,
                to_x,
                to_y,
                dash,
                ..
            } => {
                if *dash == DashPattern::DashDot {
                    dash_dot_found = true;
                }
                if in_clip && (x - to_x).abs() < 0.01 && (y - to_y).abs() > 0.5 {
                    vertical_xs.push(*x);
                }
            }
            Draw::Curve { .. } => curve_count += 1,
            Draw::ArrowHead { length, width, .. } => {
                assert!((*length - 5.0).abs() < 0.01);
                assert!((*width - 3.2).abs() < 0.01);
                arrow_count += 1;
            }
            Draw::Rect {
                x,
                y,
                width,
                height,
            } => card_rects.push((*x, *y, *width, *height)),
            Draw::FillRect {
                x,
                y,
                width,
                height,
                ..
            } => label_rects.push((*x, *y, *width, *height)),
            Draw::Text { text, .. } => texts.push_str(text),
            _ => {}
        }
    }
    assert!(dash_dot_found, "DashDot pattern must be emitted for 宿敌");
    assert!(
        curve_count >= 2,
        "same-column edge and self-loop must emit Draw::Curve, got {curve_count}"
    );
    assert!(
        arrow_count >= 2,
        "directed association & self-loop & legend must emit arrowheads, got {arrow_count}"
    );
    // Check channel separation across distinct vertical stems in the first gap
    vertical_xs.sort_by(f32::total_cmp);
    let mut distinct_channels: Vec<f32> = Vec::new();
    for vx in vertical_xs {
        if distinct_channels
            .last()
            .is_none_or(|prev| (vx - prev).abs() > 2.9)
        {
            distinct_channels.push(vx);
        }
    }
    assert!(
        distinct_channels.len() >= 2,
        "multi-edges between the same pair must separate into distinct channels >=3pt apart"
    );
    // Verify placed edge labels do not collide with any node card
    for &(lx, ly, lw, lh) in &label_rects {
        for &(cx, cy, cw, ch) in &card_rects {
            let overlap = lx < cx + cw && lx + lw > cx && ly < cy + ch && ly + lh > cy;
            assert!(!overlap, "edge label must not overlap person cards");
        }
    }
    // Dynamic legend lists card-only relation type under 仅列于人物卡片
    assert!(texts.contains("仅列于人物卡片：密友"));
    assert!(texts.contains("宿敌"));
    assert!(texts.contains("师徒"));

    // Verify full PDF generation succeeds and is valid PDF 2.0
    let (bytes, report) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
    assert_eq!(inspect_pdf(bytes).unwrap().pages().len(), report.pages);
}

#[test]
fn dionysus_network_chart_and_books_verify_determinism_colors_and_biography_sections() {
    use layout::Draw;
    let (data, ids) = dionysus_fixture();

    // 1. Network chart (untiled & tiled, grayscale & color) determinism & color checks
    for tiled in [false, true] {
        for color_mode in [ColorMode::Grayscale, ColorMode::Color] {
            let mut p = plan(Format::Chart);
            p.scope.parent_types.push("custom".into());
            p.scope.association_mode = AssociationMode::WithinSelected;
            p.scope.exclude = vec![ids["outsider"].clone()];
            p.chart.layout = ChartLayout::Network;
            p.chart.tiled = tiled;
            p.chart.color_mode = color_mode;
            p.chart.association_display = AssociationDisplay::LinesAndCards;

            let (bytes1, report1) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
            let (bytes2, report2) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
            assert_eq!(report1.people, 10);
            assert_eq!(report1.pages, report2.pages);
            assert_eq!(
                serde_json::to_value(&report1.entries).unwrap(),
                serde_json::to_value(&report2.entries).unwrap()
            );
            assert_eq!(inspect_pdf(bytes1).unwrap().pages().len(), report1.pages);
            assert_eq!(inspect_pdf(bytes2).unwrap().pages().len(), report2.pages);

            // Inspect Draw ops directly for color mode invariants and card boundary safety
            let selection = selection::select(&data, &p).unwrap();
            let font = typography::Typography::new().unwrap();
            let refs = BTreeMap::new();
            let mut book = layout::Layout::new(&p, &font, &refs);
            book.chapter(Chapter::Tree);
            charts::draw(&mut book, &selection, &job(), true).unwrap();
            let mut saw_colored_stroke = false;
            let mut overview_text = String::new();
            for sheet in &book.pages {
                let mut clip = None;
                for op in &sheet.ops {
                    match op {
                        Draw::ClipStart {
                            x,
                            y,
                            width,
                            height,
                        } => clip = Some((*x, *y, *width, *height)),
                        Draw::ClipEnd => clip = None,
                        Draw::Rect {
                            x,
                            y,
                            width,
                            height,
                        } if tiled => {
                            let (cx, cy, cw, ch) = clip.unwrap();
                            assert!(
                                *x >= cx - 0.01
                                    && *y >= cy - 0.01
                                    && x + width <= cx + cw + 0.01
                                    && y + height <= cy + ch + 0.01,
                                "network card must never be cut by tile boundaries"
                            );
                        }
                        Draw::Line { color, .. }
                        | Draw::Curve { color, .. }
                        | Draw::ArrowHead { color, .. } => {
                            if color_mode == ColorMode::Grayscale {
                                assert!(
                                    color.0 == color.1 && color.1 == color.2,
                                    "grayscale mode must emit neutral strokes, got {color:?}"
                                );
                            } else if color.0 != color.1 || color.1 != color.2 {
                                saw_colored_stroke = true;
                            }
                        }
                        Draw::Text { text, .. } => overview_text.push_str(text),
                        _ => {}
                    }
                }
            }
            if color_mode == ColorMode::Color {
                assert!(
                    saw_colored_stroke,
                    "color mode should emit high-contrast colored strokes"
                );
            }
            if tiled {
                assert!(overview_text.contains("关系网络挂图 · 分幅总览"));
            }
        }
    }

    // 2. Modern horizontal & Traditional vertical books (both generations+grayscale and network+color per §9.2)
    for format in [Format::Modern, Format::Traditional] {
        for (layout_mode, color_mode) in [
            (ChartLayout::Generations, ColorMode::Grayscale),
            (ChartLayout::Network, ColorMode::Color),
        ] {
            let mut p = plan(format);
            p.scope.parent_types.push("custom".into());
            p.scope.association_mode = AssociationMode::WithinSelected;
            p.scope.exclude = vec![ids["outsider"].clone()];
            p.chart.layout = layout_mode;
            p.chart.color_mode = color_mode;

            let (bytes, report) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
            assert_eq!(report.people, 10);
            assert_eq!(inspect_pdf(bytes).unwrap().pages().len(), report.pages);

            let selection = selection::select(&data, &p).unwrap();
            let font = typography::Typography::new().unwrap();
            let refs = BTreeMap::new();
            let book = layout::book(
                &data,
                &p,
                &selection,
                &render::Assets::default(),
                &font,
                &refs,
                &job(),
            )
            .unwrap();
            let all_text: String = book
                .pages
                .iter()
                .flat_map(|s| s.ops.iter())
                .filter_map(|op| match op {
                    Draw::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(all_text.contains("亲属关系"));
            assert!(all_text.contains("关联关系"));
            assert!(all_text.contains("徒弟（师徒）"));
            assert!(all_text.contains("师父（师徒）"));
            assert!(all_text.contains("宿敌"));
            assert!(all_text.contains("〔异说：俄耳甫斯教传统〕"));
            assert!(all_text.contains("与范围外人物（未收录详情）"));
            assert!(
                !all_text.contains("范围外秘密证人"),
                "out-of-scope person's name must never leak into biographies"
            );
            assert!(
                all_text.contains("《酒神的伴侣》"),
                "Chapter::Sources must aggregate association sources and citations"
            );
        }
    }
}

#[test]
fn cross_column_edges_never_pierce_intermediate_cards_and_rightmost_curves_stay_in_bounds() {
    use layout::Draw;

    // 1. Audit Dionysus charts across both layouts and tiled/untiled modes
    let (dionysus, ids) = dionysus_fixture();
    for layout_mode in [ChartLayout::Generations, ChartLayout::Network] {
        for tiled in [false, true] {
            let mut p = plan(Format::Chart);
            p.scope.parent_types.push("custom".into());
            p.scope.association_mode = AssociationMode::WithinSelected;
            p.scope.exclude = vec![ids["outsider"].clone()];
            p.chart.layout = layout_mode;
            p.chart.tiled = tiled;
            p.chart.association_display = AssociationDisplay::LinesAndCards;

            let selection = selection::select(&dionysus, &p).unwrap();
            let font = typography::Typography::new().unwrap();
            let refs = BTreeMap::new();
            let mut book = layout::Layout::new(&p, &font, &refs);
            book.chapter(Chapter::Tree);
            charts::draw(&mut book, &selection, &job(), true).unwrap();

            for sheet in &book.pages {
                let mut clip: Option<(f32, f32, f32, f32)> = None;
                let mut cards: Vec<(f32, f32, f32, f32)> = Vec::new();
                let mut lines: Vec<(f32, f32, f32, f32)> = Vec::new();
                for op in &sheet.ops {
                    match *op {
                        Draw::ClipStart {
                            x,
                            y,
                            width,
                            height,
                        } => clip = Some((x, y, width, height)),
                        Draw::ClipEnd => clip = None,
                        Draw::Rect {
                            x,
                            y,
                            width,
                            height,
                        } if clip.is_some() => cards.push((x, y, width, height)),
                        Draw::Line {
                            x, y, to_x, to_y, ..
                        } if clip.is_some() => {
                            let (cx, _, cw, _) = clip.unwrap();
                            assert!(
                                x >= cx - 0.01
                                    && to_x >= cx - 0.01
                                    && x <= cx + cw + 0.01
                                    && to_x <= cx + cw + 0.01,
                                "line outside clip bounds in {layout_mode:?} tiled={tiled}"
                            );
                            lines.push((x, y, to_x, to_y));
                        }
                        Draw::Curve {
                            x,
                            c1_x,
                            c2_x,
                            to_x,
                            ..
                        } if clip.is_some() => {
                            let (cx, _, cw, _) = clip.unwrap();
                            for px in [x, c1_x, c2_x, to_x] {
                                assert!(
                                    px >= cx - 0.01 && px <= cx + cw + 0.01,
                                    "curve control/end x={px} outside clip [{cx}, {}] in {layout_mode:?} tiled={tiled}",
                                    cx + cw
                                );
                            }
                        }
                        Draw::ArrowHead { tip_x, .. } if clip.is_some() => {
                            let (cx, _, cw, _) = clip.unwrap();
                            assert!(
                                tip_x >= cx - 0.01 && tip_x <= cx + cw + 0.01,
                                "arrowhead x={tip_x} outside clip [{cx}, {}] in {layout_mode:?} tiled={tiled}",
                                cx + cw
                            );
                        }
                        _ => {}
                    }
                }
                for &(x1, y1, x2, y2) in &lines {
                    let min_x = x1.min(x2);
                    let max_x = x1.max(x2);
                    let min_y = y1.min(y2);
                    let max_y = y1.max(y2);
                    for &(rx, ry, rw, rh) in &cards {
                        let pierces = max_x > rx + 0.5
                            && min_x < rx + rw - 0.5
                            && max_y > ry + 0.5
                            && min_y < ry + rh - 0.5;
                        assert!(
                            !pierces,
                            "edge ({x1},{y1})->({x2},{y2}) pierces card ({rx},{ry},{rw},{rh}) in {layout_mode:?} tiled={tiled}"
                        );
                    }
                }
            }
        }
    }

    // 2. Rightmost-column SelfLoop & SameColumn curves on 3-column A4 tiled & untiled charts
    let project_id = id(740_000);
    let mut data = empty_project_data(&project_id);
    // Gen 1 (col 0): P0, Gen 2 (col 1): P1, Gen 3 (col 2, rightmost on A4): P2 & P3
    for (i, label) in ["一世祖", "二世", "三世甲", "三世乙"]
        .into_iter()
        .enumerate()
    {
        add_person(&mut data, &project_id, &id(740_001 + i), label);
    }
    let rt_mentor = id(740_100);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_mentor,
        "association",
        "师徒",
        "directed",
        "师父",
        "徒弟",
        "dash_dot",
        "amber",
        1,
    );
    data.collections.get_mut("relationships").unwrap().extend([
        json!({"id": id(740_201), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(740_001), "toPersonId": id(740_002), "sourceIds": []}),
        json!({"id": id(740_202), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(740_002), "toPersonId": id(740_003), "sourceIds": []}),
        json!({"id": id(740_203), "projectId": project_id, "category": "parent", "type": "biological", "fromPersonId": id(740_002), "toPersonId": id(740_004), "sourceIds": []}),
        // Rightmost column same-column directed association (P2 -> P3)
        json!({"id": id(740_204), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_mentor, "fromPersonId": id(740_003), "toPersonId": id(740_004), "sourceIds": []}),
        // Rightmost column self-loop (P2 -> P2)
        json!({"id": id(740_205), "projectId": project_id, "category": "association", "type": "custom", "relationTypeId": &rt_mentor, "fromPersonId": id(740_003), "toPersonId": id(740_003), "sourceIds": []}),
    ]);

    for tiled in [true, false] {
        let mut p = plan(Format::Chart);
        p.scope.association_mode = AssociationMode::WithinSelected;
        p.chart.layout = ChartLayout::Generations;
        p.chart.tiled = tiled;
        p.chart.association_display = AssociationDisplay::LinesAndCards;

        let selection = selection::select(&data, &p).unwrap();
        let font = typography::Typography::new().unwrap();
        let refs = BTreeMap::new();
        let mut book = layout::Layout::new(&p, &font, &refs);
        book.chapter(Chapter::Tree);
        charts::draw(&mut book, &selection, &job(), true).unwrap();

        let mut curves = 0usize;
        let mut arrows = 0usize;
        for sheet in &book.pages {
            let mut clip: Option<(f32, f32, f32, f32)> = None;
            for op in &sheet.ops {
                match *op {
                    Draw::ClipStart {
                        x,
                        y,
                        width,
                        height,
                    } => clip = Some((x, y, width, height)),
                    Draw::ClipEnd => clip = None,
                    Draw::Curve {
                        x,
                        c1_x,
                        c2_x,
                        to_x,
                        ..
                    } if clip.is_some() => {
                        let (cx, _, cw, _) = clip.unwrap();
                        for px in [x, c1_x, c2_x, to_x] {
                            assert!(
                                px >= cx - 0.01 && px <= cx + cw + 0.01,
                                "rightmost curve x={px} clipped outside [{cx}, {}] (tiled={tiled})",
                                cx + cw
                            );
                        }
                        curves += 1;
                    }
                    Draw::ArrowHead { tip_x, .. } if clip.is_some() => {
                        let (cx, _, cw, _) = clip.unwrap();
                        assert!(
                            tip_x >= cx - 0.01 && tip_x <= cx + cw + 0.01,
                            "rightmost arrow x={tip_x} clipped outside [{cx}, {}] (tiled={tiled})",
                            cx + cw
                        );
                        arrows += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(
            curves >= 2 && arrows >= 2,
            "expected both rightmost-column same-column curve and self-loop + arrowheads (tiled={tiled}), got curves={curves} arrows={arrows}"
        );
    }
}

#[test]
#[ignore = "explicit 10000-person + 6000-association stress & perf benchmark"]
fn ten_thousand_people_with_associations_generations_and_network_stress() {
    let mut data = fixture(10_000);
    let project_id = data.project["id"].as_str().unwrap().to_owned();
    let rt_mentor = id(850_001);
    let rt_rival = id(850_002);
    let rt_ally = id(850_003);
    add_relation_type(
        &mut data,
        &project_id,
        &rt_mentor,
        "association",
        "师徒",
        "directed",
        "师父",
        "徒弟",
        "dash_dot",
        "amber",
        10,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_rival,
        "association",
        "宿敌",
        "symmetric",
        "",
        "",
        "short_dashed",
        "red",
        20,
    );
    add_relation_type(
        &mut data,
        &project_id,
        &rt_ally,
        "association",
        "同盟",
        "symmetric",
        "",
        "",
        "dotted",
        "blue",
        30,
    );
    let rt_ids = [&rt_mentor, &rt_rival, &rt_ally];
    let rels = data.collections.get_mut("relationships").unwrap();
    for i in 0..6_000usize {
        let a = (i * 13) % 10_000;
        let b = (a + 1 + (i % 7)) % 10_000;
        rels.push(json!({
            "id": id(860_000 + i),
            "projectId": project_id,
            "category": "association",
            "type": "custom",
            "relationTypeId": rt_ids[i % 3],
            "fromPersonId": id(a),
            "toPersonId": id(b),
            "sourceIds": []
        }));
    }

    for chart_layout in [ChartLayout::Generations, ChartLayout::Network] {
        let mut p = plan(Format::Chart);
        p.scope.association_mode = AssociationMode::WithinSelected;
        p.chart.layout = chart_layout;
        p.chart.tiled = true;
        p.chart.association_display = AssociationDisplay::LinesAndCards;
        p.chart.color_mode = ColorMode::Color;

        let start = std::time::Instant::now();
        let (bytes, report) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
        let elapsed_ms = start.elapsed().as_millis();
        assert_eq!(report.people, 10_000);
        assert_eq!(report.relationships, 9_998 + 6_000);
        assert_eq!(
            inspect_pdf(bytes.clone()).unwrap().pages().len(),
            report.pages
        );
        // Verify deterministic layout & pagination on repeated run
        let (_, report2) = render::generate(&data, &p, &BTreeMap::new(), &job()).unwrap();
        assert_eq!(report.pages, report2.pages);
        assert_eq!(
            report
                .entries
                .iter()
                .map(|e| (&e.id, e.number, e.page))
                .collect::<Vec<_>>(),
            report2
                .entries
                .iter()
                .map(|e| (&e.id, e.number, e.page))
                .collect::<Vec<_>>()
        );
        eprintln!(
            "stress-10k-assoc layout={chart_layout:?} people={} relationships={} pages={} elapsed_ms={} bytes={}",
            report.people,
            report.relationships,
            report.pages,
            elapsed_ms,
            bytes.len()
        );

        // Verify fast cancellation response on 10k + 6k dataset
        let cancel_job = job();
        cancel_job.cancel.store(true, Ordering::Relaxed);
        let cancel_start = std::time::Instant::now();
        assert!(render::generate(&data, &p, &BTreeMap::new(), &cancel_job).is_err());
        assert!(cancel_start.elapsed().as_millis() < 100);
    }
}
