export function validateProviderLists(policy, known, fields) {
  for (const field of fields) {
    const list=policy[field];
    if(list!==undefined && (!Array.isArray(list) || (field!=='ignore' && !list.length) ||
       new Set(list).size!==list.length || list.some(provider=>!known.has(provider))))
      throw Error('Invalid provider '+field);
  }
}
