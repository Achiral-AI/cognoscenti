use anyhow::Result;
use clap::Parser;
use cognoscenti::adapter::run_baseline_replay;
use cognoscenti::generator::{generate, to_jsonl, GeneratorConfig};
use cognoscenti::lint::lint_stream_file;
use cognoscenti::manifest::sha256_file;
use cognoscenti::runner::{BenchmarkConfig, BenchmarkRunner};

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("build-info") => {
            use cognoscenti::manifest::{checkout_commit, current_commit, executable_hash};
            println!(
                "{}",
                serde_json::json!({"build":current_commit(),"checkout":checkout_commit(),"sha256":executable_hash()?})
            );
            return Ok(());
        }
        Some("compare-audits") => {
            let files: Vec<_> = std::env::args().skip(2).collect();
            anyhow::ensure!(files.len() == 2, "compare-audits RECORD.json REPLAY.json");
            let load = |file: &str| cognoscenti::results::RunFile::load(std::path::Path::new(file));
            println!(
                "{}",
                serde_json::to_string_pretty(&cognoscenti::audit::compare(
                    &load(&files[0])?,
                    &load(&files[1])?
                )?)?
            );
            return Ok(());
        }
        _ => {}
    }

    // `report` has its own arguments, so it is picked off before the flat
    // benchmark flags are parsed.
    if std::env::args().nth(1).as_deref() == Some("report") {
        let args = cognoscenti::report::ReportArgs::parse_from(
            std::env::args().skip(1).enumerate().map(|(i, a)| {
                if i == 0 {
                    "cognoscenti report".to_string()
                } else {
                    a
                }
            }),
        );
        let index = cognoscenti::report::run_report(&args)?;
        println!("report written to {}", index.display());
        return Ok(());
    }

    if std::env::args().nth(1).as_deref() == Some("procedural") {
        let args = cognoscenti::procedural_cli::ProceduralArgs::parse_from(
            std::env::args().skip(1).enumerate().map(|(i, a)| {
                if i == 0 {
                    "cognoscenti procedural".to_string()
                } else {
                    a
                }
            }),
        );
        return cognoscenti::procedural_cli::run(&args);
    }

    if std::env::args().nth(1).as_deref() == Some("rebuild-results") {
        let args = cognoscenti::rebuild::RebuildArgs::parse_from(
            std::env::args().skip(1).enumerate().map(|(i, a)| {
                if i == 0 {
                    "cognoscenti rebuild-results".to_string()
                } else {
                    a
                }
            }),
        );
        let out = cognoscenti::rebuild::run_rebuild(&args)?;
        println!(
            "results rebuilt from the replicate log written to {}",
            out.display()
        );
        return Ok(());
    }

    let config = BenchmarkConfig::parse();

    if let Some(path) = &config.generate_use_learning {
        let sha = cognoscenti::use_learning::write_use_learning_stream(path, config.seed)?;
        println!("Generated {path} (use-learning, seed {})", config.seed);
        println!("sha256 {sha}");
        return Ok(());
    }

    if let Some(path) = &config.generate_stream {
        return generate_stream_file(&config, path);
    }

    if let Some(path) = &config.lint_stream {
        let issues = lint_stream_file(path)?;
        anyhow::ensure!(
            issues.is_empty(),
            "dataset lint failed: {} issue(s)",
            issues.len()
        );
        return Ok(());
    }

    if config.replay_stream.is_some() {
        return run_baseline_replay(&config);
    }

    let mut runner = BenchmarkRunner::new(config)?;
    runner.run()?;

    Ok(())
}

fn generate_stream_file(config: &BenchmarkConfig, path: &str) -> Result<()> {
    let generator = GeneratorConfig {
        seed: config.seed,
        scope_trials: config.scope_trials,
        supersession_chains: config.items_per_category,
        retrieval_questions: config.items_per_category,
        owner_trials: config.items_per_category,
        individual_items: config.items_per_category,
        agent_items: config.items_per_category,
        paraphrase_pairs: config.items_per_category,
        stable_items: config.items_per_category,
        profile: match config.generate_profile.as_str() {
            "codename" => Default::default(),
            "natural-names" => cognoscenti::generator::Profile::NaturalNames,
            other => {
                anyhow::bail!("--generate-profile must be codename or natural-names, got {other}")
            }
        },
    };
    let stream = generate(&generator);
    std::fs::write(path, to_jsonl(&stream, &generator))?;
    println!(
        "Generated {path}: {} event(s), {} question(s), seed {}",
        stream.events().count(),
        stream.questions().count(),
        config.seed
    );
    println!("sha256 {}", sha256_file(path)?);
    let issues = lint_stream_file(path)?;
    anyhow::ensure!(
        issues.is_empty(),
        "generated stream failed lint: {} issue(s)",
        issues.len()
    );
    Ok(())
}
