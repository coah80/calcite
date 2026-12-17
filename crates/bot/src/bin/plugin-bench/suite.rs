use std::collections::{BTreeMap,BTreeSet};
use std::path::Path;
use std::time::Instant;

use super::{corpus,play};

struct Case<'a> {
    plugins: Vec<&'static str>,
    steps: Vec<&'a str>,
}

fn scenarios()->BTreeMap<&'static str,Case<'static>>{
    include_str!("scenarios.txt").trim().split("\n\n").map(|block|{
        let mut lines = block.lines();
        let header = lines.next().expect("scenario").strip_prefix('[').and_then(|s|s.strip_suffix(']')).expect("case header");
        let mut fields = header.split_ascii_whitespace();
        let name = fields.next().expect("case name");
        (name,Case{plugins:fields.collect(),steps:lines.collect()})
    }).collect()
}

pub(super) fn dependencies(manifest:&BTreeMap<&'static str,corpus::Plugin>, roots:&[&str])->Result<Vec<&'static str>,String>{
    let mut ordered=Vec::new();
    let mut pending=roots.iter().rev().copied().collect::<Vec<_>>();
    while let Some(slug)=pending.pop(){
        if ordered.contains(&slug){continue;}
        let input=manifest.get(slug).ok_or_else(||format!("unknown jar {slug}"))?;
        ordered.push(input.name);
        pending.extend(input.dependencies.iter().rev().copied());
    }
    Ok(ordered)
}

pub fn run(mode:&str,dir:&Path,selected:&[String])->Result<(),String>{
    let manifest = corpus::manifest();
    let cases = if mode=="play"{
        let (roots,steps)=selected.split_first().ok_or("expected a comma-separated list of plugins")?;
        if steps.is_empty(){return Err("expected at least one step".into());}
        let plugins=dependencies(&manifest,&roots.split(',').collect::<Vec<_>>())?;
        BTreeMap::from([("custom",Case{plugins,steps:steps.iter().map(String::as_str).collect()})])
    }else if mode=="suite" {
        scenarios()
    } else {
        manifest.values().filter(|plugin|mode=="fetch"||plugin.destination.is_none()).map(|plugin|{
            let plugins=vec![plugin.name];
            let mut steps=plugin.checks.clone();
            steps.extend(["join Sam","console op Sam","Sam /plugins","wait 1000","memory","quit Sam"]);
            (plugin.name,Case{plugins,steps})
        }).collect()
    };
    let selected=if mode=="play"{&[][..]}else{selected};
    for name in selected {
        if !cases.contains_key(name.as_str()){
            return Err(format!("unknown {mode} entry {name}"));
        }
    }
    let policy=std::env::var_os("CALCITE_BENCH_NETWORK");
    let grants=if mode=="suite" && let Some(path)=&policy{
        let data=std::fs::read_to_string(path).map_err(|error|error.to_string())?;
        serde_saphyr::from_str::<BTreeMap<String,Vec<String>>>(&data)
            .map_err(|_|"expected a network policy mapping plugins to HTTP origins")?
    }else{BTreeMap::new()};
    let mut pending = Vec::new();
    let mut skipped=0;
    for (name,mut case) in cases {
        if !selected.is_empty() && !selected.iter().any(|s|s==name){
            continue;
        }
        if mode=="suite" && let Some(required)=case.steps.first().and_then(|s|s.strip_prefix("requires-network ")){
            if let Some(plugin)=required.split_ascii_whitespace().find(|&key|grants.get(key).is_none_or(Vec::is_empty)){
                let reason=format!("no network grant for {plugin}");
                if !selected.is_empty(){return Err(format!("{name} requires network access, {reason}"));}
                skipped+=1;
                println!("Skipping online case {name} with {reason}");
                continue;
            }
            case.steps.remove(0);
        }
        if selected.is_empty() && mode=="suite" && policy.is_none()
            && case.plugins.iter().any(|s|manifest[s].name.starts_with("exp-")||manifest[s].name.starts_with("geyser")){
            skipped+=1;
            println!("Skipping online case {name} with no network policy");
            continue;
        }
        pending.push((name,case));
    }
    let jobs = match std::env::var("CALCITE_BENCH_JOBS") {
        Ok(count) if matches!(mode,"suite"|"corpus") => count.parse::<usize>().ok().filter(|&n|n>0)
            .ok_or("CALCITE_BENCH_JOBS must be a positive integer")?,
        _ => 1,
    };
    let jobs=jobs.min(pending.len());
    let queue=std::sync::Mutex::new(pending.into_iter());
    let run_cases=|| {
        let mut results=Vec::new();
        let mut fetched=BTreeSet::new();
        loop {
            let next=queue.lock().expect("scenario queue").next();
            let Some((name,case))=next else {break;};
            println!("\n=== {mode} {name} ===");
            let start=Instant::now();
            let result=(|| {
                let mut files = Vec::new();
                let mut extras=Vec::new();
                for slug in dependencies(&manifest,&case.plugins)? {
                    let plugin = &manifest[slug];
                    if mode=="fetch" {
                        if fetched.insert(slug){plugin.fetch(dir)?;}
                    } else {
                        let jar=plugin.verified(dir)?;
                        match plugin.destination{
                            None=>files.push(jar),
                            Some(path)=>extras.push((jar,path)),
                        }
                    }
                }
                if mode=="fetch" { Ok(()) }else{ play(&files,&extras,&case.steps) }
            })();
            results.push((name,start.elapsed(),result));
        }
        results
    };
    let mut results=std::thread::scope(|scope| {
        let workers=(1..jobs).map(|_|scope.spawn(run_cases)).collect::<Vec<_>>();
        let mut results=run_cases();
        for worker in workers {results.extend(worker.join().expect("scenario worker"));}
        results
    });
    results.sort_by_key(|row|row.0);
    let mut passed=0;
    println!("\nmode\tname\tresult\tseconds\tdetail");
    for (name,elapsed,result) in &results {
        let (status,detail) = match result {
            Ok(()) => {
                passed+=1;
                ("pass","")
            }
            Err(error)=>("fail",error.as_str()),
        };
        println!("{mode}\t{name}\t{status}\t{:.2}\t{detail}",elapsed.as_secs_f64());
    }
    let mut summary = format!("{mode} {passed}/{} passed",results.len());
    if skipped!=0{summary.push_str(&format!(", {skipped} online cases skipped"));}
    if passed==results.len(){
        println!("{summary}");
        Ok(())
    }else{
        Err(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scenario_has_inputs_and_assertions(){
        let manifest = corpus::manifest();
        let cases = scenarios();
        assert_eq!(cases.len(),include_str!("scenarios.txt").trim().split("\n\n").count());
        for (name,case) in cases {
            let plugins=dependencies(&manifest,&case.plugins).unwrap();
            for plugin in &plugins {
                for dependency in &manifest[plugin].dependencies {
                    assert!(plugins.contains(dependency),"{name} requires {dependency}");
                }
            }
            assert!(case.steps.iter().any(|s|s.starts_with("expect ")||s.starts_with("reject ")),"{name}");
        }
    }
}
