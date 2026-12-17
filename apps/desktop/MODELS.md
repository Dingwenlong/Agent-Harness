# Local writing and coding models

These optional components run on the local Windows CPU. Model files are unmodified. The package builder checks the binary and model files against `models-win.json`. The app does not download them at runtime.

| Component | Upstream | License file |
| --- | --- | --- |
| Qwen2.5-1.5B-Instruct Q4_K_M | [Qwen](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF) | Apache 2.0, LICENSE-Qwen |
| Qwen2.5-0.5B-Instruct Q4_K_M | [Qwen](https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF) | Apache 2.0, LICENSE-Qwen |
| llama-completion, ggml | [llama.cpp b13409, CPU x64](https://github.com/ggml-org/llama.cpp/releases/tag/b13409) | MIT, LICENSE-llama.cpp |
| libomp | [LLVM OpenMP](https://github.com/llvm/llvm-project/tree/main/openmp) | Apache 2.0 with LLVM exceptions, LICENSE-LLVM-OpenMP |

The original `llama-b13409-bin-win-cpu-x64.zip` has SHA-256 `ad24386308a83f5c28ecb31343afad4c801374958711b6633c139774f0dee8db`. For a model-enabled build, place the files listed in the manifest and the three license files together in the model input directory. Only these names are included, along with this notice and the manifest.
