//! `thyme` CLI: run `<file.thyme>` directly, check/parse, or boot the RV32I + 2D/3D GPU demo.

mod eval;
mod rv_codegen;

use eval::Interpreter;
use rv_codegen::compile_fn_to_rv32i;
use std::env;
use std::fs;
use std::path::Path;
use thyme_ast::{Expr, Item};
use thyme_emu::asm::{addi, ecall, lui, sb, sw};
use thyme_emu::{LaptopBoard, GPU_CMD_CLEAR, GPU_CMD_PRESENT, GPU_CMD_RECT_2D, GPU_CMD_TRI_3D};
use thyme_parser::parse;

fn main() {
    let args: Vec<String> = env::args().collect();
    let Some(first) = args.get(1) else {
        print_usage();
        return;
    };

    match first.as_str() {
        "check" => {
            let path = args.get(2).unwrap_or_else(|| usage());
            cmd_check(path);
        }
        "parse" => {
            let path = args.get(2).unwrap_or_else(|| usage());
            cmd_parse(path);
        }
        "run" => {
            let path = args.get(2).unwrap_or_else(|| usage());
            cmd_run(path);
        }
        "demo" => {
            let out = args.get(2).map(|s| s.as_str()).unwrap_or("thyme_vm_frame.ppm");
            cmd_demo(out);
        }
        "boot" => {
            let path = args.get(2).unwrap_or_else(|| usage());
            let out = args.get(3).map(|s| s.as_str()).unwrap_or("thyme_os_frame.ppm");
            cmd_boot(path, out);
        }
        "--version" | "-V" | "version" => {
            println!("thyme {}", env!("CARGO_PKG_VERSION"));
        }
        "--help" | "-h" | "help" => {
            print_usage();
        }
        path if path.ends_with(".thyme") || Path::new(path).exists() => {
            cmd_run(path);
        }
        other => {
            eprintln!("Unknown command or missing file: {other}\n");
            usage();
        }
    }
}

fn print_usage() {
    println!("Thyme v{} — Unified hardware, OS, and general-purpose language", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  thyme <program.thyme>      Run a Thyme program (or inspect hardware boards)");
    println!("  thyme check <file.thyme>   Lex & parse a Thyme file and validate memory maps");
    println!("  thyme parse <file.thyme>   Dump the parsed AST");
    println!("  thyme demo  [frame.ppm]    Boot the RV32I + 2D/3D GPU virtual PC demo");
    println!("  thyme boot  <os.thyme> [p] Compile @entry kmain() to RV32I & boot LaptopBoard");
    println!("  thyme --version            Print version");
}

fn usage() -> ! {
    print_usage();
    std::process::exit(1);
}

fn read_and_parse(path: &str) -> thyme_ast::Program {
    let src = fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("Failed to read {path}: {e}");
        std::process::exit(1);
    });
    parse(&src).unwrap_or_else(|err| {
        eprintln!("{err}");
        std::process::exit(1);
    })
}

fn cmd_run(path: &str) {
    let program = read_and_parse(path);
    validate_board_maps(&program);

    let mut interp = Interpreter::new(&program);
    if interp.has_fn("main") {
        if let Err(err) = interp.call_fn("main", vec![]) {
            eprintln!("runtime error: {err}");
            std::process::exit(1);
        }
    } else {
        summarize_program(path, &program);
    }
}

fn cmd_check(path: &str) {
    let program = read_and_parse(path);
    validate_board_maps(&program);
    summarize_program(path, &program);
}

fn summarize_program(path: &str, program: &thyme_ast::Program) {
    println!("OK: {path} ({} top-level items)", program.items.len());
    for item in &program.items {
        match item {
            Item::Cpu(h) => println!("  cpu    {} ({} members)", h.name, h.members.len()),
            Item::Gpu(h) => println!("  gpu    {} ({} members)", h.name, h.members.len()),
            Item::Device(h) => println!("  device {} ({} members)", h.name, h.members.len()),
            Item::Board(b) => {
                println!("  board  {} ({} components, {} memory maps)", b.name, b.fields.len(), b.maps.len())
            }
            Item::Fn(f) => println!("  fn     {} ({} params)", f.name, f.params.len()),
            Item::ExternVar(v) => println!("  extern {}", v.name),
        }
    }
}

fn validate_board_maps(program: &thyme_ast::Program) {
    for item in &program.items {
        if let Item::Board(b) = item {
            for map in &b.maps {
                let mut ranges: Vec<(u128, u128, &str)> = Vec::new();
                for entry in &map.entries {
                    if let (Expr::Int(start), Expr::Int(end)) = (&entry.start, &entry.end) {
                        if start > end {
                            eprintln!(
                                "error: in board '{}', memory map range for '{}' has start (0x{start:x}) > end (0x{end:x})",
                                b.name, entry.device
                            );
                            std::process::exit(1);
                        }
                        for &(rs, re, rdev) in &ranges {
                            if *start <= re && rs <= *end {
                                eprintln!(
                                    "error: in board '{}', memory map overlap between '{}' (0x{rs:x}..0x{re:x}) and '{}' (0x{start:x}..0x{end:x})",
                                    b.name, rdev, entry.device
                                );
                                std::process::exit(1);
                            }
                        }
                        ranges.push((*start, *end, &entry.device));
                    }
                }
            }
        }
    }
}

fn cmd_parse(path: &str) {
    let program = read_and_parse(path);
    println!("{program:#?}");
}

fn cmd_boot(path: &str, out_path: &str) {
    let program = read_and_parse(path);
    validate_board_maps(&program);
    let words = compile_fn_to_rv32i(&program, "kmain").unwrap_or_else(|e| {
        eprintln!("compile error: {e}");
        std::process::exit(1);
    });
    println!("Compiled kmain() -> {} RV32I instructions ({} bytes)", words.len(), words.len() * 4);
    let mut board = LaptopBoard::new(true);
    board.ram.load_words(0, &words);
    let steps = board.run(100_000);
    println!(
        "Halted: {} | Instructions executed: {} | Final PC: 0x{:08x} | Frames: {}",
        board.cpu.halted, steps, board.cpu.pc, board.gpu.frames_presented
    );
    if board.gpu.frames_presented > 0 {
        let p = Path::new(out_path);
        match board.gpu.save_ppm(p) {
            Ok(()) => println!("Saved {}x{} framebuffer to {}", board.gpu.width, board.gpu.height, p.display()),
            Err(e) => eprintln!("Failed to save framebuffer: {e}"),
        }
    }
}

fn cmd_demo(out_path: &str) {
    println!("Booting Thyme LaptopBoard (RISC-V RV32I + 16 MiB RAM + SerialOut + 2D/3D ThymeGPU)...");
    let mut board = LaptopBoard::new(true);

    let mut prog: Vec<u32> = Vec::new();
    prog.push(lui(1, 0x1000_0000));
    for ch in b"[serial] Thyme OS booted on RV32I + ThymeGPU (2D/3D)!\n" {
        prog.push(addi(2, 0, *ch as i32));
        prog.push(sb(1, 2, 0));
    }

    prog.push(lui(3, 0x2000_0000));
    let mut gpu_write = |offset: i32, val: u32| {
        let hi = val.wrapping_add(0x800) & 0xFFFF_F000;
        let lo = (val as i32) - (hi as i32);
        prog.push(lui(4, hi));
        if lo != 0 {
            prog.push(addi(4, 4, lo));
        }
        prog.push(sw(3, 4, offset));
    };

    // 1. Clear framebuffer to dark slate
    gpu_write(0x0C, 0xFF0F_172A);
    gpu_write(0x08, GPU_CMD_CLEAR);

    // 2. 2D desktop window chrome
    gpu_write(0x0C, 0xFF1E_293B);
    gpu_write(0x10, 0); gpu_write(0x14, 0); gpu_write(0x18, 320); gpu_write(0x1C, 22);
    gpu_write(0x08, GPU_CMD_RECT_2D);

    gpu_write(0x0C, 0xFF22_C55E);
    gpu_write(0x10, 8); gpu_write(0x14, 5); gpu_write(0x18, 12); gpu_write(0x1C, 12);
    gpu_write(0x08, GPU_CMD_RECT_2D);

    gpu_write(0x0C, 0xFF33_4155);
    gpu_write(0x10, 36); gpu_write(0x14, 30); gpu_write(0x18, 248); gpu_write(0x1C, 152);
    gpu_write(0x08, GPU_CMD_RECT_2D);

    gpu_write(0x0C, 0xFF0B_1120);
    gpu_write(0x10, 40); gpu_write(0x14, 44); gpu_write(0x18, 240); gpu_write(0x1C, 134);
    gpu_write(0x08, GPU_CMD_RECT_2D);

    gpu_write(0x0C, 0xFF1E_293B);
    gpu_write(0x10, 0); gpu_write(0x14, 188); gpu_write(0x18, 320); gpu_write(0x1C, 12);
    gpu_write(0x08, GPU_CMD_RECT_2D);

    // 3. 3D Z-buffered shaded pyramid
    gpu_write(0x20, 160); gpu_write(0x24, 56);  gpu_write(0x28, 30);
    gpu_write(0x2C, 224); gpu_write(0x30, 154); gpu_write(0x34, 60);
    gpu_write(0x38, 178); gpu_write(0x3C, 166); gpu_write(0x40, 20);
    gpu_write(0x44, 0xFFFF_D166);
    gpu_write(0x48, 0xFF3A_86FF);
    gpu_write(0x4C, 0xFF83_38EC);
    gpu_write(0x08, GPU_CMD_TRI_3D);

    gpu_write(0x20, 160); gpu_write(0x24, 56);  gpu_write(0x28, 15);
    gpu_write(0x2C, 96);  gpu_write(0x30, 158); gpu_write(0x34, 45);
    gpu_write(0x38, 178); gpu_write(0x3C, 166); gpu_write(0x40, 15);
    gpu_write(0x44, 0xFF22_C55E);
    gpu_write(0x48, 0xFF06_B6D4);
    gpu_write(0x4C, 0xFFF4_3F5E);
    gpu_write(0x08, GPU_CMD_TRI_3D);

    gpu_write(0x08, GPU_CMD_PRESENT);
    prog.push(ecall());

    board.ram.load_words(0, &prog);
    let steps = board.run(50_000);

    println!(
        "Halted: {} | Instructions executed: {} | Frames presented: {}",
        board.cpu.halted, steps, board.gpu.frames_presented
    );

    let path = Path::new(out_path);
    match board.gpu.save_ppm(path) {
        Ok(()) => println!("Saved {}x{} framebuffer to {}", board.gpu.width, board.gpu.height, path.display()),
        Err(e) => eprintln!("Failed to save framebuffer: {e}"),
    }
}
