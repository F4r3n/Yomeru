# MeCab with IPADIC, and Python with Sudachi's core dictionary.
with import (builtins.getFlake "nixpkgs") { };
symlinkJoin {
  name = "yomeru-analyzers";
  paths = [
    mecab
    (python3.withPackages (p: [ p.sudachipy p.sudachidict-core ]))
  ];
}
