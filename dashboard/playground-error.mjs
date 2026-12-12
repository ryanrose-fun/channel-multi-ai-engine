const names = {deepseek:'DeepSeek', mistral:'Mistral', kimi:'Kimi', google:'Google', openai:'OpenAI', anthropic:'Anthropic', amazon:'Amazon', qwen:'Qwen'};

function diagnosis(attempt) {
  if (attempt.outcome === 'unconfigured') return ['Provider key is missing.', 'Configure the provider key before retrying.'];
  if (attempt.reason === 'provider_quota_exhausted') return ['API quota exhausted.', 'Retry after the provider restores quota.'];
  if (attempt.status === 402) return ['Payment required by the provider.', 'Retry after provider billing is active.'];
  if (attempt.reason === 'model_high_demand') return ['The model is experiencing high demand.', 'Try again later.'];
  if (attempt.status === 429) {
    const delay = attempt.retry_after_seconds;
    return [attempt.reason === 'simulated_openai_429' ? 'Simulated rate limit.' : 'Provider rate limit reached.',
      Number.isInteger(delay) && delay > 0 ? 'Retry after '+delay+' seconds.' : 'Wait before retrying.'];
  }
  if ([401,403].includes(attempt.status)) return ['The provider rejected access.', 'Check the provider key and model permissions before retrying.'];
  if (attempt.status === 404) return ['The provider could not find the model or endpoint.', 'Check the model and endpoint before retrying.'];
  if (attempt.status === 400) return ['The provider rejected the request parameters.', 'Correct the request before retrying.'];
  return [attempt.status ? 'Provider returned HTTP '+attempt.status+'.' : 'Channel could not confirm the outcome.', 'Check the request receipt before retrying.'];
}

export function playgroundFailure(error, selectedModel) {
  const data = error.detail;
  if (!data) return selectedModel+' · Channel could not read a response. Check Requests before retrying.';
  const attempts = Array.isArray(data.attempts) ? data.attempts : [];
  const lines = [];
  let retry;
  for (const attempt of attempts) {
    const [reason, advice] = diagnosis(attempt);
    const status = attempt.status ? ' (HTTP '+attempt.status+')' : '';
    lines.push((names[attempt.provider] ?? attempt.provider)+' · '+attempt.model+status+' — '+reason);
    retry = advice;
  }
  if (!lines.length) {
    lines.push(selectedModel+' · '+(typeof data.error === 'string' ? data.error : 'Channel rejected the request.'));
    retry = error.http === 401 ? 'Check the Channel client key before retrying.' : 'Resolve the reported issue before retrying.';
  }
  if (data.billing_status === 'pending' || error.retryBlocked) retry = 'Do not resend yet. Check Requests for the final status.';
  if (data.request) lines.push('Receipt ID: '+data.request);
  return [...lines,retry].join('\n');
}
