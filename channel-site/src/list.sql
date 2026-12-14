SELECT m.id, weekly_usage, usage_unit, latency_ms, throughput_tps, name, context_length, json_extract(metadata,'$.created') AS created,
        json_extract(metadata,'$.architecture.input_modalities') AS inputs,
        json_extract(metadata,'$.architecture.output_modalities') AS outputs,
        json_extract(metadata,'$.pricing.prompt') AS prompt,
        json_extract(metadata,'$.pricing.completion') AS completion
      FROM openrouter_models m LEFT JOIN openrouter_model_metrics stats ON stats.id=m.id ORDER BY created DESC, m.id
