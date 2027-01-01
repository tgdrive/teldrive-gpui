{
  description = "Native GPUI desktop client for Teldrive";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "aarch64-linux" "x86_64-linux" "aarch64-darwin" "x86_64-darwin" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          linuxDeps = pkgs.lib.optionals pkgs.stdenv.isLinux [
            pkgs.fontconfig
            pkgs.freetype
            pkgs.libxkbcommon
            pkgs.wayland
            pkgs.xorg.libX11
            pkgs.xorg.libxcb
            pkgs.vulkan-loader
            pkgs.openssl
            pkgs.mpv-unwrapped
          ];
          darwinDeps = pkgs.lib.optionals pkgs.stdenv.isDarwin [
            pkgs.mpv-unwrapped
          ];
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = linuxDeps ++ darwinDeps;
            LD_LIBRARY_PATH = pkgs.lib.optionalString pkgs.stdenv.isLinux (pkgs.lib.makeLibraryPath linuxDeps);
            DYLD_LIBRARY_PATH = pkgs.lib.optionalString pkgs.stdenv.isDarwin (pkgs.lib.makeLibraryPath darwinDeps);
          };
        });
    };
}
