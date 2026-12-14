use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use bytes::Bytes;
use mustache::MapBuilder;
use serde::{Deserialize, Serialize};

use crate::dir::resolve_dir;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReportStatus {
    Success,
    Danger,
}

pub(crate) struct ReportInput<'a> {
    pub(crate) passed: BTreeSet<PathBuf>,
    pub(crate) failed: BTreeSet<PathBuf>,
    pub(crate) new: BTreeSet<PathBuf>,
    pub(crate) deleted: BTreeSet<PathBuf>,
    pub(crate) expected: BTreeSet<PathBuf>,
    pub(crate) actual: BTreeSet<PathBuf>,
    pub(crate) differences: BTreeSet<PathBuf>,
    pub(crate) json: &'a Path,
    pub(crate) actual_dir: &'a Path,
    pub(crate) expected_dir: &'a Path,
    pub(crate) diff_dir: &'a Path,
    pub(crate) report: &'a Path,
    /// Building the self-contained report parses the Mustache template and
    /// copies the embedded JS/CSS payload. Skip that work unless the caller
    /// actually requested an HTML report.
    pub(crate) render_html: bool,
    // extendedErrors: boolean,
    pub(crate) url_prefix: Option<url::Url>,
    pub(crate) enable_client_additional_detection: bool,
    pub(crate) source_json: Option<&'a Path>,
    pub(crate) diff_image_extention: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportItem {
    pub(crate) raw: String,
    pub(crate) encoded: String,
}

impl From<PathBuf> for ReportItem {
    fn from(item: PathBuf) -> Self {
        let encoded = encode_file_path(&item);
        ReportItem {
            raw: item.display().to_string(),
            encoded,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct XimgdiffConfig {
    pub(crate) enabled: bool,
    pub(crate) worker_url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportJsonInput {
    r#type: ReportStatus,
    has_new: bool,
    new_items: Vec<ReportItem>,
    has_deleted: bool,
    deleted_items: Vec<ReportItem>,
    has_passed: bool,
    passed_items: Vec<ReportItem>,
    has_failed: bool,
    failed_items: Vec<ReportItem>,
    actual_dir: PathBuf,
    expected_dir: PathBuf,
    diff_dir: PathBuf,
    diff_image_extention: &'static str,
    ximgdiff_config: XimgdiffConfig,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonReport {
    pub failed_items: BTreeSet<PathBuf>,
    pub new_items: BTreeSet<PathBuf>,
    pub deleted_items: BTreeSet<PathBuf>,
    pub passed_items: BTreeSet<PathBuf>,
    pub expected_items: BTreeSet<PathBuf>,
    pub actual_items: BTreeSet<PathBuf>,
    pub diff_items: BTreeSet<PathBuf>,
    pub actual_dir: String,
    pub expected_dir: String,
    pub diff_dir: String,
}

fn encode_file_path(file_path: &Path) -> String {
    file_path
        .display()
        .to_string()
        .split(std::path::MAIN_SEPARATOR)
        .map(|p| urlencoding::encode(p).into())
        .collect::<Vec<String>>()
        .join(std::path::MAIN_SEPARATOR_STR)
}

pub(crate) struct Reports {
    pub(crate) json: JsonReport,
    pub(crate) html: Option<Bytes>,
}

/// Render an image directory path for a reg.json entry, optionally resolved
/// against `url` when `urlPrefix` was supplied. Falls back to the bare
/// relative path on unjoinable URLs (e.g. malformed prefix, non-hierarchical
/// scheme) rather than panicking — classic reg-cli lets garbage
/// url-prefixes through silently, so we do the same and log. `urlPrefix` is
/// validated at the clap layer (it takes `url::Url` directly), so this
/// fallback is defensive and almost never exercised.
pub fn create_dir_for_json_report<'a>(
    json: &'a Path,
    dir: &'a Path,
    url: Option<url::Url>,
) -> String {
    let relative = resolve_dir(json, dir).to_string_lossy().to_string();
    if let Some(url) = url {
        match url.join(&relative) {
            Ok(u) => u.to_string(),
            Err(e) => {
                tracing::warn!(
                    url = %url,
                    relative = %relative,
                    error = %e,
                    "url_prefix.join failed — falling back to relative path in reg.json",
                );
                relative
            }
        }
    } else {
        relative
    }
}

// A saved report stores image paths relative to the source JSON. Resolve
// them without touching the filesystem, since the images may be hosted elsewhere.
fn html_dir(report: &Path, source_json: Option<&Path>, dir: &Path) -> PathBuf {
    let Some(source) = source_json else {
        return resolve_dir(report, dir);
    };
    if dir.has_root() || url::Url::parse(&dir.to_string_lossy()).is_ok() {
        return dir.to_owned();
    }

    // pathdiff counts a leading "." as a component when only one path has it.
    let report = report.strip_prefix(".").unwrap_or(report);
    let source = source.strip_prefix(".").unwrap_or(source);
    let base = resolve_dir(report, &crate::dir::dirname(source));
    let path = base.join(dir);
    if path.as_os_str().is_empty() {
        return PathBuf::from(".");
    }
    path.components()
        .map(|part| urlencoding::encode(&part.as_os_str().to_string_lossy()).into_owned())
        .collect::<Vec<_>>()
        .join("/")
        .into()
}

pub fn create_reports(input: ReportInput) -> Reports {
    // The JSON-only path is the common CLI/library case. Move the sets into
    // the result instead of cloning every PathBuf merely to drop the originals
    // at the end of this function.
    if !input.render_html {
        return Reports {
            json: JsonReport {
                failed_items: input.failed,
                new_items: input.new,
                deleted_items: input.deleted,
                passed_items: input.passed,
                expected_items: input.expected,
                actual_items: input.actual,
                diff_items: input.differences,
                actual_dir: create_dir_for_json_report(
                    input.json,
                    input.actual_dir,
                    input.url_prefix.clone(),
                ),
                expected_dir: create_dir_for_json_report(
                    input.json,
                    input.expected_dir,
                    input.url_prefix.clone(),
                ),
                diff_dir: create_dir_for_json_report(input.json, input.diff_dir, input.url_prefix),
            },
            html: None,
        };
    }

    let json_report = JsonReport {
        failed_items: input.failed.clone(),
        new_items: input.new.clone(),
        deleted_items: input.deleted.clone(),
        passed_items: input.passed.clone(),
        expected_items: input.expected.clone(),
        actual_items: input.actual.clone(),
        diff_items: input.differences.clone(),
        actual_dir: create_dir_for_json_report(
            input.json,
            input.actual_dir,
            input.url_prefix.clone(),
        ),
        expected_dir: create_dir_for_json_report(
            input.json,
            input.expected_dir,
            input.url_prefix.clone(),
        ),
        diff_dir: create_dir_for_json_report(input.json, input.diff_dir, input.url_prefix.clone()),
    };

    let html_report = {
        let report = input.report;
        let template = include_str!("../../../template/template.html");
        let js = include_str!("../../../report/ui/dist/report.js");
        let css = include_str!("../../../report/ui/dist/style.css");
        // Favicon payloads are committed PNG bytes under `report/assets/`.
        // Classic reg-cli embeds them as data URLs too
        // (`src/report.js::loadFaviconAsDataURL`) so the report is a single
        // self-contained HTML file — no separate asset fetch at view time.
        let favicon_success: &[u8] =
            include_bytes!("../../../report/assets/favicon_success.png");
        let favicon_failure: &[u8] =
            include_bytes!("../../../report/assets/favicon_failure.png");

        let json = ReportJsonInput {
            r#type: if input.failed.is_empty() {
                ReportStatus::Success
            } else {
                ReportStatus::Danger
            },
            has_new: !input.new.is_empty(),
            new_items: input.new.into_iter().map(ReportItem::from).collect(),
            has_deleted: !input.deleted.is_empty(),
            deleted_items: input.deleted.into_iter().map(ReportItem::from).collect(),
            has_passed: !input.passed.is_empty(),
            passed_items: input.passed.into_iter().map(ReportItem::from).collect(),
            has_failed: !input.failed.is_empty(),
            failed_items: input.failed.into_iter().map(ReportItem::from).collect(),
            actual_dir: html_dir(report, input.source_json, input.actual_dir),
            expected_dir: html_dir(report, input.source_json, input.expected_dir),
            diff_dir: html_dir(report, input.source_json, input.diff_dir),
            diff_image_extention: input.diff_image_extention,
            ximgdiff_config: XimgdiffConfig {
                enabled: input.enable_client_additional_detection,
                worker_url: "./worker.js".to_string(),
            },
        };

        // Render with base64-encoded PNG bytes so the `<link rel="shortcut
        // icon" href="{{&faviconData}}">` placeholder gets a self-contained
        // data URL. Choice of success/failure favicon mirrors
        // `json.type == Success/Danger` (i.e. presence of failures/new/deleted
        // in the report), same rule classic uses.
        let favicon_bytes = match &json.r#type {
            ReportStatus::Success => favicon_success,
            ReportStatus::Danger => favicon_failure,
        };
        let favicon_data = format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(favicon_bytes)
        );
        let data = MapBuilder::new()
            .insert_str("js", js)
            .insert_str("css", css)
            .insert_str("faviconData", favicon_data)
            .insert_str(
                "report",
                serde_json::to_string(&json).expect("should convert."),
            )
            .build();
        let template = mustache::compile_str(template).expect("should compile template.");
        let mut html = vec![];
        template
            .render_data(&mut html, &data)
            .expect("should render report.");
        Some(html.into())
    };

    Reports {
        json: json_report,
        html: html_report,
    }
}

/// Build a JUnit XML document byte-compatible with classic reg-cli's
/// `src/report.js` output (via `xmlbuilder2`).
///
/// ```xml
/// <?xml version="1.0"?>
/// <testsuites name="reg-cli tests" tests="N" failures="M">
///   <testsuite name="reg-cli" tests="N" failures="M">
///     <testcase name="passed.png"/>
///     <testcase name="failed.png">
///       <failure message="failed"/>
///     </testcase>
///   </testsuite>
/// </testsuites>
/// ```
///
/// Semantics (match classic exactly):
///   - `failedItems` always emit `<failure message="failed"/>`.
///   - `newItems` / `deletedItems` become `<failure message="newItem"|"deletedItem"/>`
///     ONLY when `extended_errors` is set; otherwise they are reported as
///     passed testcases.
///   - `passedItems` emit bare `<testcase name="..."/>`.
///   - `tests` / `failures` attributes appear on BOTH `<testsuites>` and the
///     nested `<testsuite>`.
///   - Output is pretty-printed with 2-space indent, no `encoding=`
///     declaration, no trailing newline (xmlbuilder2's `prettyPrint: true`).
pub(crate) fn build_junit_xml(report: &JsonReport, extended_errors: bool) -> String {
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    // Classify items. In non-extended mode, new/deleted are treated as
    // successful tests so CI doesn't go red on baseline additions.
    let mut passed_names: Vec<String> = Vec::new();
    let mut failure_cases: Vec<(String, &'static str)> = Vec::new();

    for p in &report.failed_items {
        failure_cases.push((p.display().to_string(), "failed"));
    }
    for p in &report.new_items {
        if extended_errors {
            failure_cases.push((p.display().to_string(), "newItem"));
        } else {
            passed_names.push(p.display().to_string());
        }
    }
    for p in &report.deleted_items {
        if extended_errors {
            failure_cases.push((p.display().to_string(), "deletedItem"));
        } else {
            passed_names.push(p.display().to_string());
        }
    }
    for p in &report.passed_items {
        passed_names.push(p.display().to_string());
    }

    let failures = failure_cases.len();
    let tests = passed_names.len() + failures;

    // Classic's testcase ordering is: failed, new, deleted, passed (the order
    // classic's forEach loop visits them). `failure_cases` already holds
    // failed→new→deleted in that order; `passed_names` holds
    // new-treated-as-passed → deleted-as-passed → passed in order.
    let mut cases: Vec<String> = Vec::with_capacity(tests);
    for p in &report.failed_items {
        cases.push(format!(
            "    <testcase name=\"{}\">\n      <failure message=\"failed\"/>\n    </testcase>",
            esc(&p.display().to_string())
        ));
    }
    for p in &report.new_items {
        if extended_errors {
            cases.push(format!(
                "    <testcase name=\"{}\">\n      <failure message=\"newItem\"/>\n    </testcase>",
                esc(&p.display().to_string())
            ));
        } else {
            cases.push(format!(
                "    <testcase name=\"{}\"/>",
                esc(&p.display().to_string())
            ));
        }
    }
    for p in &report.deleted_items {
        if extended_errors {
            cases.push(format!(
                "    <testcase name=\"{}\">\n      <failure message=\"deletedItem\"/>\n    </testcase>",
                esc(&p.display().to_string())
            ));
        } else {
            cases.push(format!(
                "    <testcase name=\"{}\"/>",
                esc(&p.display().to_string())
            ));
        }
    }
    for p in &report.passed_items {
        cases.push(format!(
            "    <testcase name=\"{}\"/>",
            esc(&p.display().to_string())
        ));
    }

    // No encoding attr, no trailing newline — matches xmlbuilder2's default
    // when created with `{ version: '1.0' }` and rendered with `prettyPrint: true`.
    if cases.is_empty() {
        format!(
            "<?xml version=\"1.0\"?>\n<testsuites name=\"reg-cli tests\" tests=\"{tests}\" failures=\"{failures}\">\n  <testsuite name=\"reg-cli\" tests=\"{tests}\" failures=\"{failures}\"/>\n</testsuites>"
        )
    } else {
        format!(
            "<?xml version=\"1.0\"?>\n<testsuites name=\"reg-cli tests\" tests=\"{tests}\" failures=\"{failures}\">\n  <testsuite name=\"reg-cli\" tests=\"{tests}\" failures=\"{failures}\">\n{cases}\n  </testsuite>\n</testsuites>",
            cases = cases.join("\n"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_report(
        passed: &[&str],
        failed: &[&str],
        new: &[&str],
        deleted: &[&str],
    ) -> JsonReport {
        let to_set = |s: &[&str]| -> BTreeSet<PathBuf> {
            s.iter().map(|x| PathBuf::from(x)).collect()
        };
        JsonReport {
            passed_items: to_set(passed),
            failed_items: to_set(failed),
            new_items: to_set(new),
            deleted_items: to_set(deleted),
            // The rest are irrelevant to junit output; empty is fine.
            expected_items: BTreeSet::new(),
            actual_items: BTreeSet::new(),
            diff_items: BTreeSet::new(),
            actual_dir: String::new(),
            expected_dir: String::new(),
            diff_dir: String::new(),
        }
    }

    #[test]
    fn moving_the_report_preserves_each_image_url() {
        let url_for = |path: &Path| {
            let mut url = url::Url::parse("https://example.org/").unwrap();
            url.path_segments_mut()
                .unwrap()
                .extend(path.iter().map(|part| part.to_str().unwrap()));
            url
        };
        let names = ["images", "build#1", "x?y", "%2F", "a b", "画像"];
        for source_dir in names {
            let source = Path::new(source_dir).join("reg.json");
            for report_dir in ["", source_dir, "public", "public/nested"] {
                let report = Path::new(report_dir).join("report.html");
                let base = url_for(&report);
                for name in names {
                    let local = Path::new(source_dir).join(name);
                    let sibling = Path::new("..").join(name);
                    for (dir, target) in [
                        (Path::new(name), local.as_path()),
                        (&sibling, Path::new(name)),
                    ] {
                        let path = html_dir(&report, Some(&source), dir);
                        let actual = base.join(&format!("{}/image.png", path.display())).unwrap();
                        let expected = url_for(&target.join("image.png"));
                        assert_eq!(actual, expected, "{source:?} {report:?} {dir:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn from_json_resolves_image_dirs_relative_to_the_html() {
        let source = Some(Path::new("artifacts/reg.json"));
        let report = Path::new("public/report.html");
        assert_eq!(
            html_dir(report, source, Path::new("diff")),
            Path::new("../artifacts/diff")
        );
        for dir in [
            "/images",
            "https://example.org/images",
            "//cdn.example.org/images",
        ] {
            assert_eq!(html_dir(report, source, Path::new(dir)), Path::new(dir));
        }
        assert_eq!(
            html_dir(Path::new("./artifacts/report.html"), source, Path::new("diff")),
            Path::new("diff")
        );
    }

    #[test]
    fn html_report_uses_source_extension_for_failed_items() {
        let failed = BTreeSet::from([PathBuf::from("foo.webp")]);
        let differences = BTreeSet::from([PathBuf::from("foo.png")]);
        let json_path = Path::new("report/out.json");
        let report_path = Path::new("report/index.html");
        let actual_dir = Path::new("actual");
        let expected_dir = Path::new("expected");
        let diff_dir = Path::new("diff");

        let reports = create_reports(ReportInput {
            passed: BTreeSet::new(),
            failed,
            new: BTreeSet::new(),
            deleted: BTreeSet::new(),
            expected: BTreeSet::new(),
            actual: BTreeSet::new(),
            differences,
            json: json_path,
            actual_dir,
            expected_dir,
            diff_dir,
            report: report_path,
            render_html: true,
            url_prefix: None,
            enable_client_additional_detection: false,
            source_json: None,
            diff_image_extention: "png",
        });

        let html = String::from_utf8(reports.html.unwrap().to_vec()).unwrap();
        let state = html
            .split_once("window['__reg__'] = ")
            .unwrap()
            .1
            .split_once(";</script>")
            .unwrap()
            .0;
        let state: serde_json::Value = serde_json::from_str(state).unwrap();

        assert_eq!(state["failedItems"][0]["raw"], "foo.webp");
        assert_eq!(state["failedItems"][0]["encoded"], "foo.webp");
    }

    #[test]
    fn html_report_template_loads_no_remote_resources() {
        let template = include_str!("../../../template/template.html");

        assert!(!template.contains("href=\"http"));
        assert!(!template.contains("src=\"http"));
    }

    // Reference bytes come from classic reg-cli (src/report.js via
    // xmlbuilder2, { version: '1.0' }, prettyPrint: true). The
    // `test/cli.test.mjs` snapshot tests pin these exact bytes, so the
    // expected strings below are the same ones the classic test suite
    // asserts on.

    #[test]
    fn junit_single_failure() {
        let r = mk_report(&[], &["sample(cal).png"], &[], &[]);
        let xml = build_junit_xml(&r, /*extended=*/ false);
        assert_eq!(
            xml,
            r#"<?xml version="1.0"?>
<testsuites name="reg-cli tests" tests="1" failures="1">
  <testsuite name="reg-cli" tests="1" failures="1">
    <testcase name="sample(cal).png">
      <failure message="failed"/>
    </testcase>
  </testsuite>
</testsuites>"#
        );
    }

    #[test]
    fn junit_passed_and_failed_mix() {
        let r = mk_report(&["ok.png"], &["bad.png"], &[], &[]);
        let xml = build_junit_xml(&r, false);
        assert_eq!(
            xml,
            r#"<?xml version="1.0"?>
<testsuites name="reg-cli tests" tests="2" failures="1">
  <testsuite name="reg-cli" tests="2" failures="1">
    <testcase name="bad.png">
      <failure message="failed"/>
    </testcase>
    <testcase name="ok.png"/>
  </testsuite>
</testsuites>"#
        );
    }

    #[test]
    fn junit_new_and_deleted_not_extended_are_passed() {
        // Without -E, new/deleted items are counted as passed tests.
        let r = mk_report(&[], &[], &["added.png"], &["gone.png"]);
        let xml = build_junit_xml(&r, false);
        assert_eq!(
            xml,
            r#"<?xml version="1.0"?>
<testsuites name="reg-cli tests" tests="2" failures="0">
  <testsuite name="reg-cli" tests="2" failures="0">
    <testcase name="added.png"/>
    <testcase name="gone.png"/>
  </testsuite>
</testsuites>"#
        );
    }

    #[test]
    fn junit_new_and_deleted_extended_are_failures() {
        // With -E, they become <failure message="newItem"|"deletedItem"/>.
        let r = mk_report(&[], &[], &["added.png"], &["gone.png"]);
        let xml = build_junit_xml(&r, true);
        assert_eq!(
            xml,
            r#"<?xml version="1.0"?>
<testsuites name="reg-cli tests" tests="2" failures="2">
  <testsuite name="reg-cli" tests="2" failures="2">
    <testcase name="added.png">
      <failure message="newItem"/>
    </testcase>
    <testcase name="gone.png">
      <failure message="deletedItem"/>
    </testcase>
  </testsuite>
</testsuites>"#
        );
    }

    #[test]
    fn junit_escapes_xml_special_chars_in_name() {
        let r = mk_report(&[], &[r#"a&b<c>d".png"#], &[], &[]);
        let xml = build_junit_xml(&r, false);
        // Only attribute-value escapes matter here (name="..."). Classic
        // xmlbuilder2 also escapes all five, but quoting is consistent.
        assert!(xml.contains(r#"name="a&amp;b&lt;c&gt;d&quot;.png""#));
    }

    #[test]
    fn junit_empty_report_has_self_closing_testsuite() {
        let r = mk_report(&[], &[], &[], &[]);
        let xml = build_junit_xml(&r, false);
        assert_eq!(
            xml,
            r#"<?xml version="1.0"?>
<testsuites name="reg-cli tests" tests="0" failures="0">
  <testsuite name="reg-cli" tests="0" failures="0"/>
</testsuites>"#
        );
    }
}
