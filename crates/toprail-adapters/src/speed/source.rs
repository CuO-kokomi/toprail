use std::collections::{hash_map::DefaultHasher, HashMap, HashSet};
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};

use super::{claude::Claude, codex::Codex, report, Sample, SpeedRange, SpeedReport};

enum Parser {
    Claude(Claude),
    Codex(Codex),
}

struct Transcript {
    parser: Parser,
    samples: Vec<Sample>,
    modified: SystemTime,
    length: u64,
    // Verify the last complete record before treating a larger file as an
    // append. Keep only a small fingerprint, never the actual transcript.
    tail: Option<(usize, u64)>,
}

const TAIL_BYTES: usize = 128;

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

impl Transcript {
    fn new(codex: bool) -> Self {
        Self {
            parser: if codex {
                Parser::Codex(Codex::default())
            } else {
                Parser::Claude(Claude::default())
            },
            samples: Vec::new(),
            modified: UNIX_EPOCH,
            length: 0,
            tail: None,
        }
    }

    fn refresh(&mut self, path: &Path, modified: SystemTime, length: u64) -> io::Result<()> {
        if self.modified == modified && self.length == length {
            return Ok(());
        }
        let mut file = File::open(path)?;
        let mut append = false;
        if let Some((size, hash)) = self
            .tail
            .filter(|_| length > self.length && modified >= self.modified)
        {
            // The cursor ends at the last parsed byte, ready for appends.
            let mut buf = [0; TAIL_BYTES];
            file.seek(SeekFrom::Start(self.length - size as u64))?;
            file.read_exact(&mut buf[..size])?;
            append = fingerprint(&buf[..size]) == hash;
        }
        if !append && self.length > 0 {
            // Includes unterminated lines, rotation and copy-truncate.
            *self = Self::new(matches!(self.parser, Parser::Codex(_)));
            file.rewind()?;
        }
        self.tail = None;
        // Stay within the metadata snapshot even while an agent is streaming.
        let mut reader = BufReader::with_capacity(64 * 1024, file.take(length - self.length));
        let mut line = Vec::new();
        const MAX_LINE: u64 = 8 * 1024 * 1024;
        let mut skipping = false;
        loop {
            line.clear();
            let read = reader
                .by_ref()
                .take(MAX_LINE)
                .read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            self.length += read as u64;
            let sealed = line.last() == Some(&b'\n');
            if self.length == length && sealed {
                let size = line.len().min(TAIL_BYTES);
                self.tail = Some((size, fingerprint(&line[line.len() - size..])));
            }
            // Attachments and tool output can be very large. Discard in
            // bounded chunks instead of retaining the largest line in RAM.
            if skipping || read as u64 == MAX_LINE {
                skipping = !sealed;
                continue;
            }
            match &mut self.parser {
                Parser::Claude(p) => p.read(&line, &mut self.samples),
                Parser::Codex(p) => p.read(&line, &mut self.samples),
            }
        }
        self.modified = modified;
        Ok(())
    }
}

/// An optional capsule read touches only the active session, never the
/// entire speed index. A partial first JSONL line is discarded. Missing
/// telemetry, stale points or an unrecognised transcript mean no speed.
pub fn session_rate(s: &toprail_core::AgentSession) -> Option<f64> {
    use toprail_core::AgentId;
    let (env, default, subdir, codex) = match s.agent_id {
        AgentId::ClaudeCode => ("CLAUDE_CONFIG_DIR", ".claude", "projects", false),
        AgentId::Codex => ("CODEX_HOME", ".codex", "sessions", true),
        _ => return None,
    };
    let root = std::env::var_os(env)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|p| p.join(default)))?
        .join(subdir)
        .canonicalize()
        .ok()?;
    let path = Path::new(s.transcript_path.as_ref()?).canonicalize().ok()?;
    let name = path.file_name()?.to_str()?.strip_suffix(".jsonl")?;
    let matches = if codex {
        name.starts_with("rollout-") && name.ends_with(&format!("-{}", s.id))
    } else {
        name == s.id
    };
    if !matches || !path.starts_with(root) || !path.is_file() {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(1024 * 1024);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(len - start).read_to_end(&mut buf).ok()?;
    let mut t = Transcript::new(codex);
    for line in buf
        .split(|byte| *byte == b'\n')
        .skip(usize::from(start > 0))
    {
        match &mut t.parser {
            Parser::Claude(p) => p.read(line, &mut t.samples),
            Parser::Codex(p) => p.read(line, &mut t.samples),
        }
    }
    let last = t.samples.last()?;
    let age = Utc::now().timestamp_millis().checked_sub(last.at)?;
    if !(0..=180_000).contains(&age)
        || last.at < s.started_at.timestamp_millis()
        || s.model.as_ref().is_some_and(|model| model != &last.model)
    {
        return None;
    }
    Some(1000.0 * last.output as f64 / f64::from(last.generation?))
}

/// Memory-only cache. Reading usage trends does not change session history, touch
/// credentials or trigger usage-provider requests. No scans while it is closed.
#[derive(Default)]
pub struct SpeedCache {
    files: HashMap<PathBuf, Transcript>,
}

impl SpeedCache {
    pub fn read(&mut self, range: SpeedRange) -> io::Result<SpeedReport> {
        let home = dirs::home_dir().ok_or(io::ErrorKind::NotFound)?;
        let root = |key, fallback| {
            std::env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(fallback))
        };
        Ok(self.scan(
            &root("CODEX_HOME", ".codex"),
            &root("CLAUDE_CONFIG_DIR", ".claude"),
            range,
            Utc::now(),
        ))
    }

    pub(super) fn scan(
        &mut self,
        codex: &Path,
        claude: &Path,
        range: SpeedRange,
        now: DateTime<Utc>,
    ) -> SpeedReport {
        let since = range.cutoff(now);
        let keep_after = SpeedRange::Calendar.cutoff(now);
        let mut live = HashSet::new();
        let mut skipped = 0;
        for (dir, is_codex) in [
            (codex.join("sessions"), true),
            (codex.join("archived_sessions"), true),
            (claude.join("projects"), false),
        ] {
            let mut pending = vec![dir];
            while let Some(root) = pending.pop() {
                let entries = match fs::read_dir(root) {
                    Ok(dir) => dir,
                    Err(e) => {
                        if e.kind() != io::ErrorKind::NotFound {
                            skipped += 1;
                        }
                        continue;
                    }
                };
                for entry in entries {
                    let Ok(entry) = entry else {
                        skipped += 1;
                        continue;
                    };
                    let Ok(ty) = entry.file_type() else {
                        skipped += 1;
                        continue;
                    };
                    if ty.is_dir() {
                        pending.push(entry.path());
                        continue;
                    }
                    if !ty.is_file() {
                        continue;
                    }
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if !name.ends_with(".jsonl")
                        || (is_codex && !name.starts_with("rollout-"))
                        || (!is_codex && name.starts_with("agent-"))
                    {
                        continue;
                    }
                    // On Windows, directory enumeration can report an old EOF
                    // until the writer closes its handle. Agents keep JSONL
                    // files open while streaming, so query the file itself.
                    #[cfg(windows)]
                    let metadata = File::open(&path).and_then(|f| f.metadata());
                    #[cfg(not(windows))]
                    let metadata = entry.metadata();
                    let Some((length, modified)) = metadata
                        .ok()
                        .and_then(|m| Some((m.len(), m.modified().ok()?)))
                    else {
                        skipped += 1;
                        continue;
                    };
                    // A short range need not read older archives. Preserve
                    // their warm cache but do not count removed files.
                    let modified_ms = DateTime::<Utc>::from(modified).timestamp_millis();
                    if modified_ms < since {
                        if modified_ms >= keep_after
                            && self
                                .files
                                .get(&path)
                                .is_some_and(|f| f.length == length && f.modified == modified)
                        {
                            live.insert(path);
                        }
                        continue;
                    }
                    let file = self
                        .files
                        .entry(path.clone())
                        .or_insert_with(|| Transcript::new(is_codex));
                    if file.refresh(&path, modified, length).is_ok() {
                        live.insert(path);
                    } else {
                        skipped += 1;
                    }
                }
            }
        }
        self.files.retain(|path, _| live.contains(path));
        report(
            self.files.values().flat_map(|f| &f.samples),
            since,
            now.timestamp_millis(),
            skipped,
            matches!(range, SpeedRange::Calendar),
        )
    }
}
