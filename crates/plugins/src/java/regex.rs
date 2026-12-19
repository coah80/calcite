use std::collections::VecDeque;
use std::sync::Arc;

use fancy_regex::{Regex, RegexBuilder};

use super::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};

pub(super) const PATTERN: &str = "java/util/regex/Pattern";
pub(super) const MATCHER: &str = "java/util/regex/Matcher";

const MAX_PATTERN: usize = 65_536;
const MAX_RESULT: usize = 4 << 20;
const MAX_CAPTURES: usize = 1024;
const CACHE_SIZE: usize = 24;
const LIMIT: usize = 1 << 20;
const UNICODE_LIMIT:usize=6<<20;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Find,
    Start,
    Full,
}

struct Pattern {
    source: String,
    flags: i32,
    mode: Mode,
    regex: Arc<Regex>,
}

#[derive(Default)]
pub(crate) struct Patterns(VecDeque<Pattern>);

fn error(message: impl Into<String>) -> Fault {
    Fault::new("java/lang/IllegalArgumentException", message)
}

fn regex_error(error: fancy_regex::Error) -> Fault {
    Fault::new("java/util/regex/PatternSyntaxException", error.to_string())
}

fn bad_index() -> Fault {
    Fault::new("java/lang/IndexOutOfBoundsException", "invalid match or group index")
}

fn byte_index(input: &str, units: i32) -> Result<usize> {
    let mut offset = 0;
    for (index, c) in input.char_indices() {
        if units == offset { return Ok(index); }
        offset += c.len_utf16() as i32;
    }
    if units == offset { Ok(input.len()) } else { Err(bad_index()) }
}

fn quoted(source: &str) -> String {
    format!("\\Q{}\\E", source.replace("\\E", "\\E\\\\E\\Q"))
}

fn optional_assertions(pattern:String)->String{
    if !pattern.contains(")?")||!pattern.contains("(?"){return pattern;}
    let mut out=String::with_capacity(pattern.len());
    let mut groups=Vec::new();
    let mut escaped=false;
    let mut class=0usize;
    let mut chars=pattern.char_indices().peekable();
    while let Some((i,c))=chars.next(){
        if escaped{escaped=false;out.push(c);continue;}
        match c{
            '\\'=>escaped=true,
            '['=>class+=1,
            ']'=>class=class.saturating_sub(1),
            '(' if class==0=>{
                let assertion=pattern[i..].starts_with("(?=")||pattern[i..].starts_with("(?!");
                groups.push(assertion);
                if assertion{out.push_str("(?:");}
            }
            ')' if class==0&&groups.pop()==Some(true)=>{
                out.push(')');
                if chars.next_if(|&(_,c)|c=='?').is_some(){out.push('|');}
            }
            _=>{}
        }
        out.push(c);
    }
    out
}

fn convert(pattern: &str, flags: i32) -> String {
    if flags & 16 != 0 { return fancy_regex::escape(pattern).into_owned(); }
    let unicode=flags&256!=0||pattern.contains("(?U)");
    let mut rest = pattern;
    let mut result = String::new();
    while let Some((before, escaped)) = rest.split_once('\\') {
        result.push_str(before);
        if let Some((range,tail))=super::unicode_blocks::pattern(escaped){
            result.push_str(&range);
            rest=tail;
            continue;
        }
        rest = match escaped.strip_prefix('Q') {
            Some(quoted) => {
                let (text, after) = quoted.split_once("\\E").unwrap_or((quoted, ""));
                result.push_str(&fancy_regex::escape(text));
                after
            }
            None if escaped.starts_with('u')&&escaped.get(5..6)==Some("-")
                &&escaped.get(1..5).is_some_and(|digits|matches!(u16::from_str_radix(digits,16),Ok(0xd800..=0xdfff)))=>{
                result.push('\u{e000}');
                &escaped[5..]
            }
            None if !unicode && escaped.starts_with(['d','D','w','W','s','S'])=>{
                let (code,tail)=escaped.split_at(1);
                result.push_str(match code{
                    "d"=>"[0-9]",
                    "D"=>"[^0-9]",
                    "w"=>"[A-Za-z_0-9]",
                    "W"=>"[^A-Za-z_0-9]",
                    "s"=>r"[ \t\n\x0B\f\r]",
                    _=>r"[^ \t\n\x0B\f\r]"
                });
                if let Some(suffix)=tail.strip_prefix('-'){result.push_str(r"\-");suffix}else{tail}
            }
            None => {
                result.push('\\');
                if let Some(c) = escaped.chars().next() {
                    result.push(c);
                    &escaped[c.len_utf8()..]
                } else { "" }
            }
        };
    }
    result.push_str(rest);
    optional_assertions(result).replace("(?U)", "(?u)").replace("(?iu)", "(?i)")
        .replace(r"\p{javaJavaIdentifierStart}",r"[\p{L}\p{Nl}\p{Sc}\p{Pc}]")
        .replace(r"\p{javaJavaIdentifierPart}",r"[\p{L}\p{Nl}\p{Sc}\p{Pc}\p{Nd}\p{Mn}\p{Mc}\p{Cf}\x00-\x08\x0E-\x1B\x7F-\x9F]")
        .replace(r"\p{javaLetterOrDigit}", r"[\p{L}\p{Nd}]").replace(r"\p{javaLetter}", r"\p{L}")
        .replace(r"\p{javaLowerCase}", r"\p{Lowercase}").replace(r"\p{javaUpperCase}", r"\p{Uppercase}")
        .replace(r"\p{Digit}",r"[0-9]").replace(r"\p{XDigit}",r"[0-9a-fA-F]")
        .replace(r"\p{Alpha}",r"[A-Za-z]").replace(r"\p{Alnum}",r"[A-Za-z0-9]")
        .replace(r"\p{Lower}",r"[a-z]").replace(r"\p{Upper}",r"[A-Z]")
        .replace(r"\p{javaDigit}", r"\p{Nd}").replace(r"\p{javaWhitespace}", r"\s")
}

impl Patterns {
    fn get(&mut self, source: &str, flags: i32, mode: Mode) -> Result<Arc<Regex>> {
        if source.len() > MAX_PATTERN { return Err(error("regular expression too large")); }
        if flags & !0x1ff != 0 { return Err(error("unknown regular expression flag")); }
        if let Some(index) = self.0.iter().position(|p| p.source == source && p.flags == flags && p.mode == mode)
            && let Some(pattern) = self.0.remove(index)
        {
            let regex = Arc::clone(&pattern.regex);
            self.0.push_front(pattern);
            return Ok(regex);
        }
        let mut modifiers = String::new();
        for (bit, flag) in [(2,'i'), (4,'x'), (8,'m'), (32,'s')] {
            if flags & bit != 0 { modifiers.push(flag); }
        }
        let mut input = convert(source, flags);
        if !modifiers.is_empty() { input = format!("(?{modifiers}){input}"); }
        let anchored = match mode {
            Mode::Find => input,
            Mode::Start => format!(r"\A(?:{input})"),
            Mode::Full => format!(r"\A(?:{input})\z"),
        };
        let unicode=anchored.contains(r"\p{")||anchored.contains(r"\P{");
        let nested_repeat=anchored.contains("){")&&anchored.matches('{').count()>1;
        let limit=if nested_repeat{16<<20}else if unicode{UNICODE_LIMIT}else{LIMIT};
        let regex = RegexBuilder::new(&anchored).ignore_numbered_groups_when_named_groups_exist(false).backtrack_limit(100_000)
            .delegate_size_limit(limit).delegate_dfa_size_limit(LIMIT).build().map_err(regex_error)?;
        if regex.captures_len() > MAX_CAPTURES { return Err(error("too many capture groups")); }
        let regex = Arc::new(regex);
        if nested_repeat{return Ok(regex);}
        self.0.push_front(Pattern { source: source.to_owned(), flags, mode, regex: Arc::clone(&regex) });
        self.0.truncate(CACHE_SIZE);
        Ok(regex)
    }
}

fn groups(captures: &fancy_regex::Captures<'_,str>, base: usize) -> Vec<Value> {
    let mut groups = Vec::with_capacity(captures.len() * 2);
    for i in 0..captures.len() {
        let pair = captures.get(i).map_or([-1, -1], |span| [(base + span.start()) as i32, (base + span.end()) as i32]);
        groups.extend(pair.map(Value::Int));
    }
    groups
}

fn span(groups: &[Value], index: usize) -> Result<Option<(usize, usize)>> {
    if groups.is_empty() { return Err(Fault::new("java/lang/IllegalStateException", "no match available")); }
    if index >= groups.len() / 2 { return Err(bad_index()); }
    let start = groups[2 * index].int()?;
    let end = groups[2 * index + 1].int()?;
    Ok((start >= 0).then_some((start as usize, end as usize)))
}

fn expand(output: &mut String, input: &str, template: &str, re: &Regex, groups: &[Value]) -> Result<()> {
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => output.push(chars.next().ok_or_else(|| error("missing escaped character"))?),
            '$' => {
                let group = if chars.next_if_eq(&'{').is_some() {
                    let mut name = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) => name.push(c),
                            None => return Err(error("expected closing '}'")),
                        }
                    }
                    re.capture_names().position(|s| s == Some(name.as_str())).ok_or_else(bad_index)?
                } else {
                    let mut n = chars.next().and_then(|c| c.to_digit(10)).ok_or_else(|| error("illegal group reference"))? as usize;
                    while let Some(next) = chars.peek().and_then(|c| c.to_digit(10)) {
                        let candidate = n * 10 + next as usize;
                        if candidate >= re.captures_len() { break; }
                        n = candidate;
                        chars.next();
                    }
                    n
                };
                if let Some((start, end)) = span(groups, group)? {
                    output.push_str(input.get(start..end).ok_or_else(bad_index)?);
                }
            }
            _ => output.push(c),
        }
        if output.len() > MAX_RESULT { return Err(Fault::invalid("regular expression result exceeds 4 MiB")); }
    }
    Ok(())
}

fn split(re: &Regex, input: &str, limit: i32, delimiters: bool) -> Result<Vec<String>> {
    let mut values = Vec::new();
    let mut last = 0;
    let mut count = 0;
    for found in re.find_iter(input) {
        if limit > 0 && count + 1 >= limit { break; }
        let item = found.map_err(regex_error)?;
        if item.end() == 0 { continue; }
        values.push(input[last..item.start()].to_owned());
        if delimiters { values.push(item.as_str().into()); }
        last = item.end();
        count += 1;
        if values.len() > 65_536 { return Err(Fault::invalid("too many split parts")); }
    }
    values.push(input[last..].to_owned());
    if limit == 0 && !input.is_empty() {
        while values.last().is_some_and(String::is_empty) { values.pop(); }
    }
    Ok(values)
}

fn replace(re: &Regex, source: &str, replacement: &str, first: bool) -> Result<String> {
    let mut result = String::new();
    let mut last = 0;
    for found in re.captures_iter(source) {
        let found = found.map_err(regex_error)?;
        let matched = found.get(0).ok_or_else(bad_index)?;
        result.push_str(&source[last..matched.start()]);
        expand(&mut result, source, replacement, re, &groups(&found, 0))?;
        last = matched.end();
        if first { break; }
    }
    result.push_str(&source[last..]);
    Ok(result)
}

impl Execution<'_> {
    pub(super) fn scanner(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        use Value::{Int,Null};
        let first=||arg(args,0);
        if self.field(this,"closed").truth()&&m.name!="close"{return Err(Fault::new("java/lang/IllegalStateException","scanner is closed"));}
        let value=match m.name{
            "<init>"=>{
                let input=first()?;
                let bytes=match self.vm.heap.class(input)?{
                    "java/lang/String"=>self.bytes(input)?.to_vec(),
                    "java/io/File"|"java/nio/file/Path"=>self.read_file(&self.file_path(input)?)?,
                    _=>self.remaining_bytes(input)?
                };
                let charset=args.get(1).map(|&v|self.text(v)).transpose()?.unwrap_or("UTF-8");
                let text=self.string(super::charset::decode(&bytes,charset)?)?;
                self.put(this,"input",text)?;
                self.put(this,"position",Int(0))?;
                Null
            }
            "useDelimiter"=>{self.put(this,"delimiter",first()?)?;this}
            "close"=>{self.put(this,"closed",true.into())?;self.put(this,"input",Null)?;Null}
            "next"|"nextLine"|"hasNext"|"hasNextLine" if args.is_empty()=>{
                let line=m.name.ends_with("Line");
                let delimiter=self.field(this,"delimiter");
                let separator=if line{r"\r\n|[\n\r\u{0085}\u{2028}\u{2029}]".into()}
                    else if delimiter==Null{r"\s+".into()}else{self.text(delimiter)?.to_owned()};
                let regex=self.vm.patterns.get(&separator,0,Mode::Find)?;
                let position=self.field(this,"position").int()? as usize;
                let source=self.text(self.field(this,"input"))?;
                let rest=&source[position..];
                let mut start=0;
                let mut end=rest.len();
                let mut after=end;
                for m in regex.find_iter(rest){
                    let found=m.map_err(regex_error)?;
                    if !line&&found.start()==0{start=found.end();}
                    else{end=found.start();after=if line{found.end()}else{end};break;}
                }
                let present=start<rest.len();
                if m.name.starts_with("has"){present.into()}
                else{
                    if !present{return Err(Fault::new("java/util/NoSuchElementException","end of input"));}
                    let text=rest[start..end].to_owned();
                    self.put(this,"position",Int((position+after) as i32))?;
                    self.string(text)?
                }
            }
            _=>return Ok(None)
        };
        Ok(Some(value))
    }

    pub(crate) fn next_span(&mut self,matcher:Value)->Result<Option<(usize,usize)>>{
        if !self.find_match(matcher,Mode::Find,None)?.truth(){return Ok(None);}
        span(&self.vm.heap.values(matcher)?,0)
    }

    pub(crate) fn regex_pattern(&mut self,source:&str,flags:i32)->Result<Value>{
        self.vm.patterns.get(source,flags,Mode::Find)?;
        let pattern=self.allocate(PATTERN,Data::Text(source.to_owned()))?;
        self.put(pattern,"flags",Value::Int(flags))?;
        Ok(pattern)
    }

    pub(crate) fn regex_matcher(&mut self,pattern:Value,input:Value)->Result<Value>{
        let matcher=self.allocate(MATCHER,Data::Values(Vec::new()))?;
        self.put(matcher,"pattern",pattern)?;
        self.reset_matcher(matcher,input,None)?;
        Ok(matcher)
    }

    pub(crate) fn find_pattern(&mut self, pattern:Value, fallback:&str)->Result<Arc<Regex>>{
        if pattern==Value::Null{self.vm.patterns.get(fallback,0,Mode::Find)}
        else{self.compile_regex(pattern,Mode::Find)}
    }

    fn compile_regex(&mut self, pattern: Value, mode: Mode) -> Result<Arc<Regex>> {
        let flags = self.field(pattern, "flags").int().unwrap_or_default();
        self.vm.patterns.get(self.vm.heap.text(pattern)?, flags, mode)
    }

    pub(super) fn string_regex(&mut self, name: &str, input: Value, pattern: Value, extra: Option<Value>) -> Result<Value> {
        let regex = self.compile_regex(pattern, if name == "matches" { Mode::Full } else { Mode::Find })?;
        let text = self.text(input)?;
        match name {
            "matches" => Ok(regex.is_match(text).map_err(regex_error)?.into()),
            "replaceFirst" | "replaceAll" => {
                let replacement = self.text(extra.ok_or_else(Fault::null)?)?;
                let result = replace(&regex, text, replacement, name == "replaceFirst")?;
                self.string(result)
            }
            _ => {
                let limit = extra.map_or(Ok(0), Value::int)?;
                let parts = split(&regex, text, limit, name == "splitWithDelimiters")?;
                self.strings_array(parts)
            }
        }
    }

    fn reset_matcher(&mut self, matcher: Value, text: Value, region: Option<(i32, i32)>) -> Result<()> {
        use Value::Int;
        let input = self.text(text)?;
        let (start, end) = match region {
            Some((start, end)) if start <= end => (byte_index(input, start)?, byte_index(input, end)?),
            Some(_) => return Err(bad_index()),
            None => (0, input.len()),
        };
        self.put(matcher, "input", text)?;
        self.put(matcher, "regionStart", Int(start as i32))?;
        self.put(matcher, "regionEnd", Int(end as i32))?;
        self.put(matcher, "next", Int(start as i32))?;
        self.put(matcher, "append", Int(0))?;
        self.put(matcher, "hitEnd", false.into())?;
        self.object_mut(matcher)?.data = Data::Values(Vec::new());
        Ok(())
    }

    fn replace_matches(&mut self,matcher:Value,replacer:Value,first:bool)->Result<Value>{
        if replacer==Value::Null{return Err(Fault::null());}
        let pattern=self.field(matcher,"pattern");
        let input=self.field(matcher,"input");
        let re=self.compile_regex(pattern,Mode::Find)?;
        self.reset_matcher(matcher,input,None)?;
        let functional=self.vm.heap.class(replacer)?!="java/lang/String";
        let mut output=String::new();
        let mut last=0;
        while let Some((start,end))=self.next_span(matcher)?{
            self.charge(8)?;
            let replacement=if functional{
                let next=self.field(matcher,"next");
                let replacement=self.apply_fn(replacer,matcher)?;
                if self.field(matcher,"input")!=input||self.field(matcher,"pattern")!=pattern||self.field(matcher,"next")!=next{
                    return Err(Fault::new("java/util/ConcurrentModificationException","replacer modified matcher"));
                }
                replacement
            }else{replacer};
            let source=self.text(input)?;
            output.push_str(source.get(last..start).ok_or_else(bad_index)?);
            expand(&mut output,source,self.text(replacement)?,&re,&self.vm.heap.values(matcher)?)?;
            last=end;
            self.put(matcher,"append",Value::Int(end as i32))?;
            if first{break;}
        }
        let tail=self.text(input)?.get(last..).ok_or_else(bad_index)?;
        if output.len().saturating_add(tail.len())>MAX_RESULT{return Err(Fault::invalid("regular expression result exceeds 4 MiB"));}
        output.push_str(tail);
        self.string(output)
    }

    fn find_match(&mut self, matcher: Value, mode: Mode, offset: Option<Value>) -> Result<Value> {
        use Value::Int;
        let re = self.compile_regex(self.field(matcher, "pattern"), mode)?;
        let text = self.field(matcher, "input");
        if let Some(offset) = offset {
            self.reset_matcher(matcher, text, None)?;
            let offset = byte_index(self.text(text)?, offset.int()?)?;
            self.put(matcher, "next", Int(offset as i32))?;
        }
        let source = self.text(text)?;
        let start = self.field(matcher, "regionStart").int()? as usize;
        let end = self.field(matcher, "regionEnd").int()? as usize;
        let region = source.get(start..end).ok_or_else(bad_index)?;
        let mut next = self.field(matcher, "next").int()? as usize;
        if mode != Mode::Find { next = start; }
        let captures = if next > end { None } else {
            re.captures_from_pos(region, next - start).map_err(regex_error)?
        };
        let (spans, next) = if let Some(captures) = captures {
            let found = captures.get(0).ok_or_else(bad_index)?;
            let mut next = start + found.end();
            if found.start() == found.end() {
                next += source[next..].chars().next().map_or(1, char::len_utf8);
            }
            (groups(&captures, start), next)
        } else { (Vec::new(), end + 1) };
        let found = !spans.is_empty();
        self.put(matcher, "next", Int(next as i32))?;
        self.put(matcher, "hitEnd", (next >= end).into())?;
        self.vm.heap.reserve(spans.len() * size_of::<Value>())?;
        self.object_mut(matcher)?.data = Data::Values(spans);
        Ok(found.into())
    }

    pub(super) fn regex_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let pattern = if m.class == PATTERN { this } else { self.field(this, "pattern") };
        let input = self.field(this, "input");
        let result = match (m.class, m.name) {
            (PATTERN, "compile") => {
                let flags = args.get(1).map_or(Ok(0), |v| v.int())?;
                let source = self.text(first()?)?.to_owned();
                self.regex_pattern(&source,flags)?
            }
            (PATTERN, "pattern" | "toString") => self.string(self.text(this)?.to_owned())?,
            (PATTERN, "flags") => self.field(this, "flags"),
            (PATTERN, "quote") => self.string(quoted(self.text(first()?)?))?,
            (PATTERN, "asPredicate" | "asMatchPredicate") => {
                let predicate = self.allocate("java/util/function/Predicate",Data::Text(m.name.to_owned()))?;
                self.put(predicate,"pattern",this)?;
                predicate
            }
            (PATTERN, "matcher") =>self.regex_matcher(this,first()?)?,
            (PATTERN, "matches") => self.string_regex(m.name, arg(args, 1)?, first()?, None)?,
            (PATTERN, "split" | "splitWithDelimiters" | "splitAsStream") => {
                let parts = self.string_regex(m.name, first()?, this, args.get(1).copied())?;
                if m.name == "splitAsStream" {
                    self.value_stream("java/util/stream/Stream", self.vm.heap.values(parts)?.to_vec())?
                } else { parts }
            }
            (MATCHER, "quoteReplacement") => self.string(self.text(first()?)?.replace('\\', "\\\\").replace('$', "\\$"))?,
            (MATCHER,"toMatchResult")=>self.copy_object(this,MATCHER)?,
            (_, "pattern") => pattern,
            (_, "usePattern") => {
                self.put(this, "pattern", first()?)?;
                self.object_mut(this)?.data = Data::Values(Vec::new());
                this
            }
            (_, "find" | "matches" | "lookingAt") => {
                let mode = match m.name { "matches" => Mode::Full, "lookingAt" => Mode::Start, _ => Mode::Find };
                self.find_match(this, mode, args.first().copied())?
            }
            (_,"namedGroups")=>{
                let regex=self.compile_regex(pattern,Mode::Find)?;
                let mut entries=Vec::new();
                for (index,name) in regex.capture_names().enumerate(){
                    if let Some(name)=name{
                        entries.push((self.string(name)?,self.boxed("java/lang/Integer",Int(index as i32))?));
                    }
                }
                let map=self.allocate("java/util/LinkedHashMap",Data::Map(entries))?;
                self.put(map,"immutable",true.into())?;
                map
            }
            (_, "groupCount") => Int(self.compile_regex(pattern, Mode::Find)?.captures_len() as i32 - 1),
            (_, "group" | "start" | "end") => {
                let index = match args.first() {
                    Some(Int(n)) => *n as usize,
                    Some(&name) => {
                        let re = self.compile_regex(pattern, Mode::Find)?;
                        let name = self.text(name)?;
                        re.capture_names().position(|n| n == Some(name)).ok_or_else(bad_index)?
                    }
                    None => 0,
                };
                let source = self.text(input)?;
                match span(&self.vm.heap.values(this)?, index)? {
                    Some((start, end)) => match m.name {
                        "group" => self.string(source.get(start..end).ok_or_else(bad_index)?.to_owned())?,
                        _ => Int(source.get(..if m.name == "start" { start } else { end }).ok_or_else(bad_index)?.encode_utf16().count() as i32),
                    }
                    None if m.name == "group" => Null,
                    None => Int(-1),
                }
            }
            (_, "hitEnd" | "hasMatch") => if m.name == "hitEnd" { self.field(this, m.name) }
                else { (!self.vm.heap.values(this)?.is_empty()).into() },
            (_, "reset") => {
                self.reset_matcher(this, args.first().copied().unwrap_or(input), None)?;
                this
            }
            (_, "regionStart" | "regionEnd") => {
                let index = self.field(this, m.name).int()? as usize;
                Int(self.text(input)?.get(..index).ok_or_else(bad_index)?.encode_utf16().count() as i32)
            }
            (_, "region") => {
                self.reset_matcher(this, input, Some((first()?.int()?, arg(args, 1)?.int()?)))?;
                this
            }
            (_, "useAnchoringBounds" | "useTransparentBounds") => {
                self.put(this, &m.name[3..], first()?)?;
                this
            }
            (_, "hasAnchoringBounds" | "hasTransparentBounds") => match self.field(this, &m.name[3..]) {
                Null => (m.name == "hasAnchoringBounds").into(),
                value => value,
            },
            (_, "appendReplacement" | "appendTail") => {
                let re = self.compile_regex(pattern, Mode::Find)?;
                let start = self.field(this, "append").int()? as usize;
                let source = self.text(input)?;
                let mut text = String::new();
                if m.name == "appendTail" {
                    text.push_str(source.get(start..).ok_or_else(bad_index)?);
                } else {
                    let groups = self.vm.heap.values(this)?;
                    let (from, end) = span(&groups, 0)?.ok_or_else(bad_index)?;
                    text.push_str(source.get(start..from).ok_or_else(bad_index)?);
                    expand(&mut text, source, self.text(arg(args, 1)?)?, &re, &groups)?;
                    self.put(this, "append", Int(end as i32))?;
                }
                let value = self.string(text)?;
                let buffer = first()?;
                self.virtual_call(buffer, "append", "(Ljava/lang/String;)Ljava/lang/StringBuilder;", &[value])?;
                if m.name == "appendTail" { buffer } else { this }
            }
            (_, "replaceAll" | "replaceFirst") => self.replace_matches(this,first()?,m.name=="replaceFirst")?,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
