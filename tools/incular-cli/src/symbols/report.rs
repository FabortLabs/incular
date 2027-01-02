//! Bounded local crash-text/Apple JSON reader. Native PCs are image-relative
//! offsets; arbitrary absolute process addresses cannot identify a build.
use super::{
    archive::{self, Archive},
    identity::{self, Format},
    tools,
};
use anyhow::{Context, Result, bail};
use std::{collections::BTreeMap, path::Path, process::Command};
use wasmparser::{Name, Parser, Payload};

const MAX_REPORT: usize = 1024 * 1024;
const MAX_FRAMES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    Pc(u64),
    WasmFunction(u32),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: String,
    pub address: Address,
}

#[derive(Debug, Default)]
pub struct Report {
    pub version: Option<String>,
    pub frames: Vec<Frame>,
}

fn number(value: &str) -> Result<u64> {
    // Native PC offsets are hexadecimal, with or without 0x.
    u64::from_str_radix(value.strip_prefix("0x").unwrap_or(value), 16)
        .context("invalid hexadecimal PC offset")
}

fn push(report: &mut Report, id: String, address: Address) -> Result<()> {
    if report.frames.len() >= MAX_FRAMES {
        bail!("crash report exceeds {MAX_FRAMES} frames");
    }
    let format = identity::validate_id(&id)?;
    if (format == Format::Wasm) != matches!(address, Address::WasmFunction(_)) {
        bail!("address kind does not match build ID");
    }
    report.frames.push(Frame { id, address });
    Ok(())
}

fn apple(text: &str) -> Result<Report> {
    // .ips may start with a separate metadata JSON object then the report.
    let data: serde_json::Value = serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(text.split_once('\n').map_or("", |(_, body)| body)))
        .context("invalid Apple crash report JSON")?;
    let images = data["usedImages"]
        .as_array()
        .context("Apple report has no usedImages")?;
    let threads = data["threads"]
        .as_array()
        .context("Apple report has no threads")?;
    let thread = data["faultingThread"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .and_then(|n| threads.get(n))
        .or_else(|| {
            threads
                .iter()
                .find(|thread| thread["triggered"].as_bool() == Some(true))
        })
        .context("Apple report has no identified faulting thread")?;
    let frames = thread["frames"]
        .as_array()
        .context("Apple report has no faulting frames")?;
    let mut report = Report::default();
    for frame in frames {
        let index = usize::try_from(frame["imageIndex"].as_u64().context("missing imageIndex")?)?;
        let uuid = images
            .get(index)
            .and_then(|image| image["uuid"].as_str())
            .context("missing image UUID")?;
        let id = format!("macho-{}", uuid.replace('-', "").to_ascii_lowercase());
        let offset = frame["imageOffset"]
            .as_u64()
            .context("missing imageOffset")?;
        push(&mut report, id, Address::Pc(offset))?;
    }
    Ok(report)
}

/// Supports a normalized text report (version/build-id/pc/wasm-function),
/// Android tombstones with BuildId per frame, Apple .ips image offsets, and
/// browser stack wasm-function indices with an explicit wasm build ID.
pub fn parse(text: &str) -> Result<Report> {
    if text.len() > MAX_REPORT {
        bail!("crash report exceeds 1 MiB");
    }
    if text.trim_start().starts_with('{') {
        return apple(text).and_then(nonempty);
    }
    let mut report = Report::default();
    let mut id: Option<String> = None;
    for line in text.lines() {
        if line.len() > 4096 {
            bail!("crash report line exceeds 4096 bytes");
        }
        let line = line.trim();
        if let Some(version) = line.strip_prefix("version ") {
            archive::segment(version)?;
            if report.version.replace(version.to_owned()).is_some() {
                bail!("crash report has multiple versions");
            }
        } else if let Some(build) = line.strip_prefix("build-id ") {
            identity::validate_id(build)?;
            id = Some(build.to_owned());
        } else if let Some(pc) = line.strip_prefix("pc ") {
            push(
                &mut report,
                id.clone().context("PC needs explicit build-id")?,
                Address::Pc(number(pc)?),
            )?;
        } else if let Some(function) = line.strip_prefix("wasm-function ") {
            push(
                &mut report,
                id.clone()
                    .context("wasm function needs explicit build-id")?,
                Address::WasmFunction(function.parse().context("invalid wasm function index")?),
            )?;
        } else if let Some(rest) = line.split_once("wasm-function[").map(|(_, rest)| rest) {
            let (function, _) = rest
                .split_once(']')
                .context("invalid browser function index")?;
            push(&mut report, id.clone().context("browser stack needs explicit wasm build-id from the published incular-build.json")?,
                Address::WasmFunction(function.parse().context("invalid wasm function index")?))?;
        } else if line.starts_with('#')
            && let Some((_, rest)) = line.split_once(" pc ")
        {
            let pc = rest
                .split_whitespace()
                .next()
                .context("invalid Android PC")?;
            let (_, build) = rest
                .rsplit_once("(BuildId:")
                .context("Android frame lacks BuildId")?;
            let build = build
                .strip_suffix(')')
                .context("invalid Android BuildId")?
                .trim()
                .to_ascii_lowercase();
            push(
                &mut report,
                format!("elf-{build}"),
                Address::Pc(number(pc)?),
            )?;
        }
        // Other crash log text is data, not a command or a file path.
    }
    nonempty(report)
}

fn nonempty(report: Report) -> Result<Report> {
    if report.frames.is_empty() {
        bail!("no build-ID-qualified frames; see cargo incular symbolize --help");
    }
    Ok(report)
}

pub(super) fn wasm_names_for_image(bytes: &[u8]) -> Result<BTreeMap<u32, String>> {
    let mut names = BTreeMap::new();
    for payload in Parser::new(0).parse_all(bytes) {
        if let Payload::CustomSection(section) = payload?
            && let wasmparser::KnownCustom::Name(reader) = section.as_known()
        {
            for names_section in reader {
                if let Name::Function(functions) = names_section? {
                    for function in functions {
                        let function = function?;
                        // A browser function index refers to the shipped
                        // (post-bindgen) module's name section, not the raw
                        // Cargo module's differently numbered functions.
                        if function.name.len() > 64 * 1024 || names.len() >= 1_000_000 {
                            bail!("wasm name section exceeds symbolization limits");
                        }
                        let name = rustc_demangle::try_demangle(function.name)
                            .map_or_else(|_| function.name.to_owned(), |name| format!("{name:#}"));
                        names.insert(function.index, name);
                    }
                }
            }
        }
    }
    if names.is_empty() {
        bail!("published wasm has no function name section");
    }
    Ok(names)
}

fn native(archive: &Archive, offset: u64) -> Result<String> {
    let pc = archive
        .base()
        .checked_add(offset)
        .context("PC offset overflow")?;
    let path = archive.executable().canonicalize()?;
    let output = tools::output(
        Command::new(tools::tool("llvm-symbolizer"))
            .current_dir(archive.directory())
            .args(["--no-debuginfod", "--no-inlines", "--functions=linkage"])
            .arg(tools::arg_with("--obj=", &path))
            .arg(format!("0x{pc:x}")),
    )?;
    let result = output.trim();
    if result.is_empty() || result.starts_with("??") {
        bail!("no symbol for image-relative PC 0x{offset:x}");
    }
    Ok(result.to_owned())
}

pub struct Symbolized {
    pub text: String,
    pub unresolved: usize,
}

/// Never guess a version or load symbols from an unverified report path.
/// Missing system modules in a mixed native stack remain explicitly unresolved.
pub fn symbolize(root: &Path, report: &Report) -> Symbolized {
    let mut archives = BTreeMap::<&str, Result<Archive>>::new();
    let mut name_maps = BTreeMap::<&str, Result<BTreeMap<u32, String>>>::new();
    let mut text = String::new();
    let mut unresolved = 0;
    for (i, frame) in report.frames.iter().enumerate() {
        use std::fmt::Write as _;
        let entry = archives
            .entry(&frame.id)
            .or_insert_with(|| archive::find(root, report.version.as_deref(), &frame.id));
        let result = match entry {
            Ok(archive) => match frame.address {
                Address::Pc(offset) => native(archive, offset),
                Address::WasmFunction(index) => {
                    match name_maps.entry(&frame.id).or_insert_with(|| {
                        wasm_names_for_image(&identity::image(&archive.symbol())?)
                    }) {
                        Ok(names) => names
                            .get(&index)
                            .cloned()
                            .with_context(|| format!("no name for wasm function {index}")),
                        Err(error) => Err(anyhow::anyhow!("{error:#}")),
                    }
                }
            },
            Err(error) => Err(anyhow::anyhow!("{error:#}")),
        };
        match result {
            Ok(name) => {
                let _ = writeln!(text, "#{i:02} {} {:?} {name}", frame.id, frame.address);
            }
            Err(error) => {
                unresolved += 1;
                let _ = writeln!(
                    text,
                    "#{i:02} {} {:?} unresolved: {error:#}",
                    frame.id, frame.address
                );
            }
        }
    }
    Symbolized { text, unresolved }
}
