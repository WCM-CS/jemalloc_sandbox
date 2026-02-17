let
  overlay = import (builtins.fetchTarball {
    url = "https://github.com/oxalica/rust-overlay/archive/master.tar.gz";
  });
  pkgs = import <nixpkgs> { overlays = [ overlay ]; };
  
  # Correct way to get a specific stable version with the overlay
  rustStable = pkgs.rust-bin.stable."1.84.0".default.override {
    extensions = [ "rust-src" "rust-analyzer" ];
  };
in

pkgs.mkShell {
  buildInputs = [
    rustStable
    pkgs.gcc
    pkgs.pkg-config
    pkgs.gnumake
    pkgs.glibc.dev
    pkgs.binutils
  ];

  # Explicitly set these as shell environment variables
  CC  = "gcc";
  CXX = "g++";
  LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";

  shellHook = ''
    # FORCE unset any poisoned variables from your system bashrc
    unset CC CXX LIBCLANG_PATH
    
    # Re-export them to point to the Nix-provided GCC
    export CC=gcc
    export CXX=g++
    export LIBCLANG_PATH="${pkgs.llvmPackages.libclang.lib}/lib"

    echo "--- Sallocator 8GB Environment Active ---"
    echo "Rust: $(rustc --version)"
    echo "CC:   $(which gcc)"
    echo "----------------------------------------"
  '';
}