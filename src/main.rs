use clap::{ArgAction, Parser};
use ignore::WalkBuilder;
use std::{
    error::Error,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
};
use zip::{CompressionMethod, ZipWriter, write::FileOptions};

#[derive(Parser, Debug)]
#[command(
    name = "zipignore",
    version,
    about = "Create an archive from files not excluded by an ignore file"
)]
struct Args {
    /// Ignore file to use
    #[arg(short = 'I', long = "input", default_value = ".gitignore")]
    input: PathBuf,

    /// Directory to archive
    #[arg(short = 'd', long = "dir", default_value = ".")]
    dir: PathBuf,

    /// Archive format: zip, tar.gz, or 7z
    #[arg(short = 'a', long = "algo", default_value = "zip")]
    algo: String,

    /// Output archive path; defaults to <directory>.<format>
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Include hidden files unless excluded by the ignore file
    #[arg(long, action = ArgAction::SetTrue)]
    include_hidden: bool,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("zipignore: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let root = args.dir.canonicalize()?;

    if !args.input.is_file() {
        return Err(format!("ignore file not found: {}", args.input.display()).into());
    }

    let format = args.algo.to_ascii_lowercase();
    if !["zip", "tar.gz", "7z"].contains(&format.as_str()) {
        return Err(format!(
            "unsupported format '{}'; choose zip, tar.gz, or 7z",
            args.algo
        )
        .into());
    }

    let output = args.output.unwrap_or_else(|| {
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("archive");
        PathBuf::from(format!("{name}.{format}"))
    });

    let output_abs = if output.is_absolute() {
        output.clone()
    } else {
        std::env::current_dir()?.join(&output)
    };

    let input_abs = args.input.canonicalize()?;

    let mut walker = WalkBuilder::new(&root);
    walker
        .hidden(!args.include_hidden)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .parents(false)
        .add_ignore(&input_abs);

    let mut files = Vec::new();
    for entry in walker.build() {
        let entry = entry?;
        let path = entry.path();

        // Archive regular files only, and don't archive the output if it is
        // located inside the directory being packed.
        if path.is_file() && path != output_abs && !path.starts_with(&output_abs) {
            files.push(path.to_path_buf());
        }
    }

    if files.is_empty() {
        eprintln!("No files matched the ignore rules.");
    }

    match format.as_str() {
        "zip" => create_zip(&root, &output_abs, &files)?,
        "tar.gz" => create_tar_gz(&root, &output_abs, &files)?,
        "7z" => create_7z(&root, &output_abs, &files)?,
        _ => unreachable!(),
    }

    println!("Created {}", output_abs.display());
    Ok(())
}

fn archive_name(root: &Path, path: &Path) -> Result<String, Box<dyn Error>> {
    let relative = path.strip_prefix(root)?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

fn create_zip(root: &Path, output: &Path, files: &[PathBuf]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let file = File::create(output)?;
    let mut zip = ZipWriter::new(file);
    let options = FileOptions::default().compression_method(CompressionMethod::Deflated);

    for path in files {
        let name = archive_name(root, path)?;
        zip.start_file(name, options)?;
        let mut input = File::open(path)?;
        io::copy(&mut input, &mut zip)?;
    }

    zip.finish()?;
    Ok(())
}

fn create_tar_gz(root: &Path, output: &Path, files: &[PathBuf]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let staging = output.with_extension("tar");
    {
        let file = File::create(&staging)?;
        let mut tar = tar::Builder::new(file);

        for path in files {
            tar.append_path_with_name(path, archive_name(root, path)?)?;
        }

        tar.finish()?;
    }

    let result = Command::new("gzip").arg("-f").arg(&staging).status()?;

    if !result.success() {
        return Err("gzip failed; install gzip and try again".into());
    }

    let generated = PathBuf::from(format!("{}.gz", staging.display()));
    fs::rename(generated, output)?;
    Ok(())
}

fn create_7z(root: &Path, output: &Path, files: &[PathBuf]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut command = Command::new("7z");
    command.arg("a").arg("-t7z").arg(output);

    for path in files {
        command.arg(path);
    }

    let status = command.current_dir(root).status()?;
    if !status.success() {
        return Err("7z failed; install the 7-Zip command-line tool".into());
    }

    Ok(())
}
