//! `test_parse_coverage.c`, `test_language.c`, `test_fqn.c`,
//! `test_discover.c`, and `test_registry.c` cases of the B7 languages.

use super::*;
use gg_extract::{QnCtx as Q, fqn_compute, fqn_file};

// ----------------------------------------------- test_parse_coverage.c

fn complete(path: &str, src: &str) -> bool {
    !x("cov", path, src).parse_incomplete
}

fn pc_dockerfile_missing_final_newline() {
    assert!(complete(
        "Dockerfile",
        "FROM mcr.microsoft.com/dotnet/aspnet:8.0\nENTRYPOINT [\"dotnet\", \"App.dll\"]"
    ));
}

fn pc_dockerfile_with_final_newline() {
    assert!(complete(
        "Dockerfile",
        "FROM mcr.microsoft.com/dotnet/aspnet:8.0\nENTRYPOINT [\"dotnet\", \"App.dll\"]\n"
    ));
}

fn pc_dockerfile_trailing_space_at_eof() {
    assert!(complete("Dockerfile", "FROM scratch\nENTRYPOINT [\"a\"] "));
}

fn pc_dockerfile_trailing_space_with_final_newline() {
    assert!(complete("Dockerfile", "FROM scratch\nENTRYPOINT [\"a\"] \n"));
}

fn pc_dockerfile_without_trailing_space_at_eof() {
    assert!(complete("Dockerfile", "FROM scratch\nENTRYPOINT [\"a\"]"));
}

fn pc_dockerfile_crlf_trailing_space_at_eof() {
    assert!(complete("Dockerfile", "FROM scratch\r\nENTRYPOINT [\"a\"] "));
}

fn pc_missing_final_newline_across_grammars() {
    assert!(complete("a.tcl", "proc foo {} {}\nproc bar {} {}"));
    assert!(complete("a.fish", "function foo\n  echo hi\nend"));
}

fn pc_makefile_unterminated_recipe() {
    for src in ["all:\n\techo hi", "all:\n\techo hi "] {
        assert!(complete("Makefile", src));
    }
}

fn pc_dockerfile_trailing_blank_at_eof() {
    for src in [
        "FROM scratch\nENTRYPOINT [\"a\"] ",
        "FROM scratch\nENTRYPOINT [\"a\"]\t",
        "FROM scratch\nENTRYPOINT [\"a\"]\u{b}",
        "FROM scratch\nENTRYPOINT [\"a\"]\u{c}",
        "FROM scratch\nENTRYPOINT [\"a\"]  \t ",
        "FROM scratch\nENTRYPOINT [\"a\"] \r",
    ] {
        assert!(complete("Dockerfile", src), "{src:?}");
    }
}

fn pc_powershell_error_ranges() {
    // Two error nodes on one line, and an error that runs to the end of the
    // file, both leave the file flagged.
    let two = x(
        "covproj",
        "two_errors.ps1",
        "Write-Host \"start\"\nwsl.exe -- bash -c $Command 2>&1\nWrite-Host \"end\"\n",
    );
    assert!(two.parse_incomplete);
    let eof = x(
        "covproj",
        "error_to_eof.ps1",
        "} else {\n    if ($a) {\n        Write-Host x\n}\n",
    );
    assert!(eof.parse_incomplete);
}

// ------------------------------------------------------ test_language.c

fn ext(path: &str, lang: &str) {
    assert_eq!(lang_of(path), Some(lang), "{path}");
}

fn lang_ext_bash() {
    ext("a.sh", "bash");
}
fn lang_ext_bash2() {
    ext("a.bash", "bash");
}
fn lang_ext_nix() {
    ext("a.nix", "nix");
}
fn lang_ext_hcl() {
    ext("a.tf", "hcl");
}
fn lang_ext_hcl2() {
    ext("a.hcl", "hcl");
}
fn lang_ext_tofu_tfvars() {
    ext("a.tofu", "hcl");
    ext("a.tfvars", "hcl");
}
fn lang_ext_dockerfile() {
    ext("a.dockerfile", "dockerfile");
}
fn lang_ext_makefile() {
    ext("a.mk", "makefile");
}
fn lang_ext_cmake() {
    ext("a.cmake", "cmake");
}
fn lang_ext_meson() {
    ext("a.meson", "meson");
}
fn lang_fn_makefile() {
    ext("Makefile", "makefile");
}
fn lang_fn_gnumakefile() {
    ext("GNUmakefile", "makefile");
}
fn lang_fn_makefile_lower() {
    ext("makefile", "makefile");
}
fn lang_fn_cmake() {
    ext("CMakeLists.txt", "cmake");
}
fn lang_fn_dockerfile() {
    ext("Dockerfile", "dockerfile");
}
/// Build files named for a variant; a template or ignore file of one is not.
fn lang_fn_dockerfile_variants() {
    for p in [
        "Dockerfile.debug",
        "Dockerfile.multiarch",
        "Dockerfile-test",
        "Dockerfile_base",
        "Containerfile",
        "Containerfile.arm64",
        "pipeline.Dockerfile",
    ] {
        ext(p, "dockerfile");
    }
    ext("Dockerfile.j2", "jinja2");
    for p in ["Dockerfile.dockerignore", "Dockerfile.", "Dockerfiles"] {
        assert_ne!(lang_of(p), Some("dockerfile"), "{p}");
    }
}
/// A name shorter than `Dockerfile` / `Containerfile` is not a variant.
fn lang_fn_short_names_read_in_bounds() {
    for p in ["a", "a.go", "go.mod", "Dock", "Dockerf", "Containe", "x.yaml"] {
        assert_ne!(lang_of(p), Some("dockerfile"), "{p}");
    }
}
fn lang_fn_meson_build() {
    ext("meson.build", "meson");
}
fn lang_fn_meson_opts() {
    ext("meson.options", "meson");
}
fn lang_fn_meson_opts_txt() {
    ext("meson_options.txt", "meson");
}
fn lang_ext_powershell() {
    ext("a.ps1", "powershell");
    ext("a.psm1", "powershell");
    ext("a.psd1", "powershell");
}
fn lang_ext_fish() {
    ext("a.fish", "fish");
}
fn lang_ext_awk() {
    ext("a.awk", "awk");
}
fn lang_ext_zsh() {
    ext("a.zsh", "zsh");
}
fn lang_ext_tcl() {
    ext("a.tcl", "tcl");
}
fn lang_ext_nickel() {
    ext("a.ncl", "nickel");
}
fn lang_ext_nasm() {
    ext("a.nasm", "nasm");
}
fn lang_ext_assembly() {
    ext("a.s", "assembly");
    ext("a.S", "assembly");
}
fn lang_ext_jinja2() {
    ext("a.j2", "jinja2");
    ext("a.jinja2", "jinja2");
    ext("a.jinja", "jinja2");
}
fn lang_ext_starlark() {
    ext("a.star", "starlark");
    ext("a.bzl", "starlark");
}
fn lang_ext_bicep() {
    ext("a.bicep", "bicep");
}
fn lang_ext_gn() {
    ext("a.gn", "gn");
    ext("a.gni", "gn");
}
fn lang_ext_bitbake() {
    ext("a.bb", "bitbake");
    ext("a.bbclass", "bitbake");
    ext("a.bbappend", "bitbake");
}
fn lang_ext_puppet() {
    ext("a.pp", "puppet");
}

// ------------------------------------------------- test_fqn.c, tests

fn fqn_file_no_extension() {
    let q = Q { project: "proj" };
    assert_eq!(fqn_file(&q, "Makefile"), "proj.Makefile.__file__");
    assert_eq!(fqn_file(&q, "LICENSE"), "proj.LICENSE.__file__");
}

fn fqn_compute_no_ext() {
    let q = Q { project: "proj" };
    assert_eq!(fqn_compute(&q, "Makefile", Some("target")), "proj.Makefile.target");
}

pub fn cases() -> Vec<Case> {
    vec![
        port(
            "pc:371",
            "dockerfile_missing_final_newline_not_flagged_issue1610",
            "Dockerfile",
            pc_dockerfile_missing_final_newline,
        ),
        port(
            "pc:387",
            "dockerfile_with_final_newline_still_clean_issue1610",
            "Dockerfile",
            pc_dockerfile_with_final_newline,
        ),
        port_note(
            "pc:402",
            "dockerfile_trailing_space_at_eof_not_flagged_issue1746",
            "Dockerfile",
            pc_dockerfile_trailing_space_at_eof,
            "the error range text is a dropped field (a)",
        ),
        port(
            "pc:420",
            "dockerfile_trailing_space_with_final_newline_clean_issue1746",
            "Dockerfile",
            pc_dockerfile_trailing_space_with_final_newline,
        ),
        port(
            "pc:430",
            "dockerfile_without_trailing_space_at_eof_clean_issue1746",
            "Dockerfile",
            pc_dockerfile_without_trailing_space_at_eof,
        ),
        port(
            "pc:440",
            "dockerfile_crlf_trailing_space_at_eof_not_flagged_issue1746",
            "Dockerfile",
            pc_dockerfile_crlf_trailing_space_at_eof,
        ),
        port_note(
            "pc:451",
            "missing_final_newline_not_flagged_across_grammars_issue1610",
            "Tcl",
            pc_missing_final_newline_across_grammars,
            "the Tcl and Fish rows; the go.mod and Hyprlang rows belong to other batches",
        ),
        port(
            "pc:532",
            "makefile_unterminated_recipe_is_parsed_issue2078",
            "Makefile",
            pc_makefile_unterminated_recipe,
        ),
        port(
            "pc:587",
            "dockerfile_trailing_blank_at_eof_not_flagged_issue1746",
            "Dockerfile",
            pc_dockerfile_trailing_blank_at_eof,
        ),
        port_note(
            "pc:891",
            "coverage_repeated_error_line_reports_one_range_issue963",
            "PowerShell",
            pc_powershell_error_ranges,
            "`error_ranges` and `error_region_count` are dropped fields; `parse_incomplete` is asserted (a)",
        ),
        port_note(
            "pc:905",
            "coverage_range_never_ends_past_the_last_line_issue963",
            "PowerShell",
            pc_powershell_error_ranges,
            "`error_ranges` is a dropped field; `parse_incomplete` is asserted (a)",
        ),
        port("lang:147", "lang_ext_bash", "Bash", lang_ext_bash),
        port("lang:151", "lang_ext_bash2", "Bash", lang_ext_bash2),
        port("lang:249", "lang_ext_nix", "Nix", lang_ext_nix),
        port("lang:381", "lang_ext_hcl", "HCL", lang_ext_hcl),
        port("lang:385", "lang_ext_hcl2", "HCL", lang_ext_hcl2),
        port("lang:392", "lang_ext_tofu_tfvars", "HCL", lang_ext_tofu_tfvars),
        port("lang:401", "lang_ext_dockerfile", "Dockerfile", lang_ext_dockerfile),
        port("lang:463", "lang_ext_makefile", "Makefile", lang_ext_makefile),
        port("lang:467", "lang_ext_cmake", "CMake", lang_ext_cmake),
        port("lang:491", "lang_ext_meson", "Meson", lang_ext_meson),
        port("lang:532", "lang_fn_makefile", "Makefile", lang_fn_makefile),
        port("lang:536", "lang_fn_gnumakefile", "Makefile", lang_fn_gnumakefile),
        port("lang:540", "lang_fn_makefile_lower", "Makefile", lang_fn_makefile_lower),
        port("lang:544", "lang_fn_cmake", "CMake", lang_fn_cmake),
        port("lang:548", "lang_fn_dockerfile", "Dockerfile", lang_fn_dockerfile),
        port(
            "lang:553",
            "lang_fn_dockerfile_variants",
            "Dockerfile",
            lang_fn_dockerfile_variants,
        ),
        port(
            "lang:571",
            "lang_fn_short_names_read_in_bounds",
            "Dockerfile",
            lang_fn_short_names_read_in_bounds,
        ),
        port("lang:585", "lang_fn_meson_build", "Meson", lang_fn_meson_build),
        port("lang:589", "lang_fn_meson_opts", "Meson", lang_fn_meson_opts),
        port("lang:593", "lang_fn_meson_opts_txt", "Meson", lang_fn_meson_opts_txt),
        port("lang:900", "lang_ext_powershell", "PowerShell", lang_ext_powershell),
        port("lang:946", "lang_ext_fish", "Fish", lang_ext_fish),
        port("lang:951", "lang_ext_awk", "AWK", lang_ext_awk),
        port("lang:956", "lang_ext_zsh", "Zsh", lang_ext_zsh),
        port("lang:961", "lang_ext_tcl", "Tcl", lang_ext_tcl),
        port("lang:998", "lang_ext_nickel", "Nickel", lang_ext_nickel),
        port("lang:1054", "lang_ext_nasm", "NASM", lang_ext_nasm),
        port("lang:1059", "lang_ext_assembly", "Assembly", lang_ext_assembly),
        port("lang:1086", "lang_ext_jinja2", "Jinja2", lang_ext_jinja2),
        port("lang:1155", "lang_ext_starlark", "Starlark", lang_ext_starlark),
        port("lang:1161", "lang_ext_bicep", "Bicep", lang_ext_bicep),
        port("lang:1197", "lang_ext_gn", "GN", lang_ext_gn),
        port("lang:1203", "lang_ext_bitbake", "BitBake", lang_ext_bitbake),
        port("lang:1289", "lang_ext_puppet", "Puppet", lang_ext_puppet),
        na(
            "lang:1384",
            "lang_probe_bytes_follow_the_name",
            "Makefile",
            'c',
            "asserts `cbm_language_probe_bytes` per name (`Makefile` reads 0 bytes); the byte-probe IO of discovery is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "lang:1402",
            "lang_classify_matches_every_content_rule",
            "BitBake",
            'c',
            "asserts content classification (`.inc` as BitBake, a shebang as Bash) through a file probe; content disambiguation is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "lang:1473",
            "lang_classify_unreadable_content_keeps_the_name_default",
            "BitBake",
            'c',
            "asserts the default language of an unreadable `.inc` file; content disambiguation is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "lang:1489",
            "lang_classify_shebang_needs_the_whole_first_line",
            "Bash",
            'c',
            "asserts a shebang counts only when the whole first line was read, through the file probe; shebang detection is not ported (PORTING.md, LangSpec rows)",
        ),
        port(
            "fqn:177",
            "fqn_compute_file_no_extension",
            "Makefile",
            fqn_file_no_extension,
        ),
        port("fqn:384", "fqn_compute_no_ext", "Makefile", fqn_compute_no_ext),
        na(
            "disc:2193",
            "shebang_bash_direct",
            "Bash",
            'c',
            "asserts discovery reads `#!/bin/bash` from a file named `bin/run`; the shebang probe is file IO of discovery and is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "disc:2223",
            "shebang_special_filename_authoritative",
            "Makefile",
            'c',
            "asserts a `Makefile` keeps its language beside a python shebang, through the file probe; shebang detection is not ported (PORTING.md, LangSpec rows)",
        ),
        na(
            "reg:899",
            "cross_language_config_caller_drops_unique_name_too",
            "Makefile",
            'a',
            "asserts `cbm_suppress_cross_language_suffix_match` for Makefile and CMake callers; the registry strategies are replaced by the v1 resolvers (design D5)",
        ),
        na(
            "reg:1185",
            "cross_language_suffix_match_drops_py_vs_js",
            "Bash",
            'a',
            "asserts `cbm_suppress_cross_language_suffix_match` with a Bash caller; the registry strategies are replaced by the v1 resolvers (design D5)",
        ),
        na(
            "reg:1304",
            "call_onto_field_follows_language_and_shape",
            "Bash",
            'a',
            "asserts `cbm_call_onto_field_policy` for Bash callers; the registry call policy is replaced by the v1 resolvers (design D5)",
        ),
    ]
}
