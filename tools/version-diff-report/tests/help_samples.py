"""各タグの --help の出力を写したもの（オプションの行。2026-11-29 に tmp/vdr-survey/bin で取得）"""

NOSPACE20_V1_0_0 = """Usage: nospace20 [OPTIONS] [FILE]

Options:
      --std <STD>
      --std-ext <STD_EXT>
      --no-std-ext
      --opt <OPT>
          - all:              すべての実用的な最適化パスを有効化
      --mode <MODE>
      --target <TARGET>
  -o, --output <OUTPUT>
  -d, --debug
      --ignore-debug
  -h, --help
  -V, --version
"""

NOSPACE20_V4_2_0 = """Usage: nospace20 [OPTIONS] [FILE]

Options:
      --std <STD>
      --std-ext <STD_EXT>
      --no-std-ext
      --opt <OPT>
          - all:              すべての実用的な最適化パスを有効化
      --target <TARGET>
  -o, --output <OUTPUT>
  -d, --debug
  -h, --help
  -V, --version
"""

NOSPACE20_V3_2_0 = NOSPACE20_V1_0_0

WHITESPACE20_V1_0_0 = """Usage: whitespace20 [OPTIONS] <FILE>

Options:
  -i, --input <FILE>           Read stdin from file
  -o, --output <FILE>          Write stdout to file
  -m, --max-steps <MAX_STEPS>  Maximum execution steps (0 = unlimited) [default: 0]
      --debug                  Show execution metrics after run
      --strict-heap            Treat uninitialized heap access as an error (like wsc default behavior)
      --randomize-heap         Return a deterministic non-zero value for uninitialized heap access
      --std-ext <STD_EXT>      Standard extensions [possible values: debug]
  -h, --help                   Print help
  -V, --version                Print version
"""

WHITESPACE20_V3_2_0 = """Usage: whitespace20 [OPTIONS] <FILE>

Options:
  -i, --input <FILE>
  -o, --output <FILE>
  -m, --max-steps <MAX_STEPS>
      --debug
      --strict-heap
      --randomize-heap
      --max-memory-cells <MAX_MEMORY_CELLS>
      --std-ext <STD_EXT>
  -h, --help
  -V, --version
"""

WHITESPACE20_V4_2_0 = WHITESPACE20_V3_2_0
