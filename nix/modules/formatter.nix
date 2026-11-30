{
  perSystem =
    { config, lib, ... }:
    let
      rustToolchain = config.packages.release.passthru.rustToolchain;
      # どのフォーマッタも扱わない、約 2.5 万個のアイコンの SVG
      icons = lib.fileset.fileFilter (file: file.hasExt "svg") ../../crates/md3-icons/assets;
    in
    {
      # 書式のチェックはソースをコピーして git に入れ直すため、扱わないアイコンをコピーから外す
      treefmt.projectRoot = lib.fileset.toSource {
        root = ../..;
        fileset = lib.fileset.difference ../.. icons;
      };
      treefmt.settings.excludes = [ "crates/md3-icons/assets/**/*.svg" ];

      treefmt.programs = {
        rustfmt = {
          enable = true;
          package = rustToolchain;
          includes = [ "*.rs" ];
        };

        mdformat = {
          enable = true;
          includes = [ "*.md" ];
          # 表（GFM）と skill の YAML frontmatter を壊さないためのプラグイン。
          plugins = ps: [
            ps.mdformat-gfm
            ps.mdformat-frontmatter
          ];
        };

        taplo = {
          enable = true;
          includes = [ "*.toml" ];
        };

        nixfmt = {
          enable = true;
        };
      };
    };
}
