export async function* streamEvents(response) {
  let pending = '';
  for await (const part of response.body.pipeThrough(new TextDecoderStream())) {
    pending += part;
    let boundary;
    while ((boundary = /\r?\n\r?\n/.exec(pending))) {
      const record = pending.slice(0, boundary.index);
      pending = pending.slice(boundary.index + boundary[0].length);
      const payload = record.split(/\r?\n/).filter(line => line.startsWith('data:'))
        .map(line => line.slice(5).trimStart()).join('\n');
      if (!payload) continue;
      yield payload;
    }
  }
  if (pending.trim()) throw Error('Incomplete stream event');
}
