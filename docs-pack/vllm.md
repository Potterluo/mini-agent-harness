# vLLM OpenAI Server Reference (Offline Context7)

## Launch Flags
- `--host 0.0.0.0 --port 8000` — Bind address and port.
- `--served-model-name <name>` — Model ID returned by `/v1/models` and matched in `chat/completions`.
- `--max-model-len <int>` — Maximum context window (prompt + completion).
- `--gpu-memory-utilization 0.90` — Fraction of GPU VRAM allocated to weights + KV cache.
- `--tensor-parallel-size <N>` — Number of GPUs/NPUs for tensor parallelism.
- `--enable-prefix-caching` — Enable Automatic Prefix Caching (APC) for KV reuse.

## Tool Calling Flags
- `--enable-auto-tool-choice` — Required when clients send `tool_choice: "auto"`.
- `--tool-call-parser hermes|llama3_json|mistral|deepseek_v3|qwen3_xml` — Match the model's chat template.
- Symptom of missing flags: `HTTP 400: "auto" tool choice requires --enable-auto-tool-choice`.

## Metrics & Health
- `GET /health` — Returns 200 when engine is ready.
- `GET /v1/models` — Lists loaded models and `max_model_len`.
- `GET /metrics` — Prometheus metrics (`vllm:gpu_cache_usage_perc`, `vllm:prefix_cache_hits_total`, `vllm:time_to_first_token_seconds`).
