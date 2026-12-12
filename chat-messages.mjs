export const requestLimits = Object.freeze({
  max_completion_tokens: 256,
  max_content_bytes: 4096,
  max_turns: 31,
  compression_max_content_bytes: 262144,
  compression_max_turns: 1023
});

export function chatMessages(messages, compress = false, retainedIndices, compressionInfo, onInvalidImage) {
  if (!Array.isArray(messages)) return null;
  const instructionRole = messages[0]?.role;
  const offset = ['system','developer'].includes(instructionRole) ? 1 : 0;
  const turns = messages.length - offset;
  const turnLimit = compress ? requestLimits.compression_max_turns : requestLimits.max_turns;
  const byteLimit = compress ? requestLimits.compression_max_content_bytes : requestLimits.max_content_bytes;
  function exceeded(unit, limit) {
    if (compressionInfo) compressionInfo.error = `Conversation exceeds ${limit} ${unit}. ${compress ? 'Shorten the input before compression.' : 'Shorten the input or enable context-compression.'}`;
    return null;
  }
  if (turns > turnLimit) return exceeded('turns', turnLimit);
  if (turns < 1 || turns % 2 === 0) return null;
  const encoder = new TextEncoder();
  const clean = [];
  const sizes = [];
  let bytes = 0;
  for (const [index, message] of messages.entries()) {
    const role = index < offset ? instructionRole : (index - offset) % 2 === 0 ? 'user' : 'assistant';
    if (message?.role !== role) return null;
    let content = message.content;
    const imageParts = Array.isArray(content) ? content.filter(part=>part?.type==='image_url') : [];
    let imageContent;
    if (imageParts.length) {
      function reject(reason){
        onInvalidImage?.(reason,index);
        return null;
      }
      if(index!==messages.length-1 || role!=='user')return reject('Place images in the final user message.');
      if(imageParts.length>2)return reject('Send at most two images in one message.');
      let urlCharacters=0;
      for(const {image_url:image} of imageParts){
        if(typeof image?.url!=='string')return reject('Supply a base64 image data URL.');
        urlCharacters+=image.url.length;
        if(urlCharacters>1400000)return reject('Reduce the combined image data URLs to 1,400,000 characters or fewer.');
        if(!/^data:image\/(png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}$/.test(image.url))
          return reject('Supply inline base64 PNG, JPEG or WebP image data.');
        if(image.detail!==undefined && image.detail!=='low')return reject('Use low image detail or omit detail.');
      }
      if(!content.some(part=>part?.type==='text' && typeof part.text==='string' && part.text.trim()))
        return reject('Include a text question alongside the images.');
      imageContent=content.map(part=>part?.type==='image_url'
        ? {type:'image_url',image_url:{url:part.image_url.url,detail:'low'}} : part);
      content=content.filter(part=>part?.type!=='image_url');
    }
    if (Array.isArray(content)) {
      if (!content.every(part => part?.type === 'text' && typeof part.text === 'string' &&
          Object.keys(part).every(key => key === 'type' || key === 'text'))) return null;
      content = content.map(part => part.text).join('');
    }
    if (typeof content !== 'string' || !content.trim()) return null;
    const size = encoder.encode(content).length;
    bytes += size;
    if (bytes > byteLimit) return exceeded('UTF-8 text bytes', byteLimit);
    sizes.push(size);
    clean.push({index, role:role === 'developer' ? 'system' : role, content:imageContent??content});
  }
  // Remove complete exchanges near the middle, keeping both ends where possible.
  while (bytes > requestLimits.max_content_bytes || clean.length - offset > requestLimits.max_turns) {
    const pairs = (clean.length - offset - 1) / 2;
    if (!pairs) {
      const last = clean[clean.length - 1];
      const remaining = requestLimits.max_content_bytes - (offset ? sizes[0] : 0);
      if(Array.isArray(last.content)){
        onInvalidImage?.('Shorten the final image question or its instruction to fit within 4096 text bytes.',last.index);
        return null;
      }
      const marker = '[...]';
      const room = remaining - marker.length;
      if (room < 8) {
        if (compressionInfo) compressionInfo.error = 'Shorten the opening instruction to leave at least 13 UTF-8 bytes for the compressed user message.';
        return null;
      }
      const encoded = encoder.encode(last.content);
      let left = Math.floor(room / 2);
      let right = encoded.length - (room - left);
      // Move both cuts to UTF-8 character boundaries.
      while ((encoded[left] & 0xc0) === 0x80) left--;
      while ((encoded[right] & 0xc0) === 0x80) right++;
      const decoder = new TextDecoder('utf-8', {ignoreBOM:true});
      last.content = decoder.decode(encoded.subarray(0,left)) + marker + decoder.decode(encoded.subarray(right));
      if (compressionInfo) {
        compressionInfo.truncated_message_index = last.index;
        compressionInfo.original_message_bytes = encoded.length;
        compressionInfo.forwarded_message_bytes = encoder.encode(last.content).length;
      }
      break;
    }
    const start = offset + 2 * Math.floor(pairs / 2);
    const [question, answer] = sizes.splice(start, 2);
    bytes -= question + answer;
    clean.splice(start, 2);
  }
  if (retainedIndices) retainedIndices.push(...clean.map(message => message.index));
  return clean.map(({role, content}) => ({role, content}));
}
