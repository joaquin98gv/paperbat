//! Checks printing without paper: `to_file <printer> <in.pdf> <out> <paper id> [per sheet] [sizing]`.
//! With "Microsoft Print to PDF", the output is a PDF.
#[cfg(windows)]
fn main() -> Result<(), String> {
    use quinti_printing::*;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    let started = std::time::Instant::now();
    if args.len() < 4 {
        for printer in printers()? {
            println!("{printer:?}");
            match printer_setup(&printer.name, None, &[]) {
                Ok(mut s) => {
                    s.settings = Vec::new();
                    println!("  {s:?} {:?}", started.elapsed());
                }
                Err(e) => println!("  {e} {:?}", started.elapsed()),
            }
        }
        return Ok(());
    }
    let file = std::path::PathBuf::from(arg(1));
    let setup = printer_setup(&arg(0), arg(3).parse().ok(), &[])?;
    let paper = setup.papers.iter().find(|p| p.id == setup.paper);
    let paper = paper.ok_or("paper")?;
    let sizes = page_sizes(&file)?;
    let layout = Layout {
        width: paper.width,
        height: paper.height,
        pages: (0..sizes.len()).collect(),
        per_sheet: arg(4).parse().unwrap_or(1),
        sizing: match arg(5).as_str() {
            "actual" => Sizing::Actual,
            "fill" => Sizing::Fill,
            _ => Sizing::Shrink,
        },
        orientation: Orientation::Auto,
    };
    let sheets = plan(&sizes, &layout);
    println!("{paper:?} {:?} {:?}", setup.margins, sheets[0]);
    let job = Job {
        printer: arg(0),
        paper: paper.id,
        color: true,
        sides: Sides::One,
        copies: 1,
        settings: setup.settings,
        title: "Quinti".into(),
    };
    print_to_file(&file, &sheets, &job, arg(2).as_ref())?;
    println!("{:?}", started.elapsed());
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
