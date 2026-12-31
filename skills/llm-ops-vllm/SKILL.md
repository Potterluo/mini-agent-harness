---
name: llm-ops-vllm
description: Troubleshooting OpenAI-compatible LLM inference servers (vLLM / SGLang): /v1/models, tool-call-parser, KV Cache /metrics, OOM.
---

# LLM Inference Ops Skill (vLLM / SGLang)

1. **Endpoint Check**: Verify `GET <base_url>/models` returns the exact `model` ID. Always bypass corporate proxies (`--noproxy '*'`) for internal IPs.
2. **Tool Calling 400 Errors**: vLLM requires `--enable-auto-tool-choice --tool-call-parser hermes` (or `deepseek_v3` / `qwen3_xml` depending on model family).
3. **KV Cache & Metrics**: Query `GET http://<host>:<port>/metrics` directly on the inference engine port (not an API gateway that strips `/metrics`).
4. **OOM / Context Limit**: Check `max_model_len`, `gpu_memory_utilization`, and available host RAM for client-side benchmark/tokenizer reconstruction.
