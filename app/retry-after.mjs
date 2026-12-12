export function retryAfterSeconds(value,now=Date.now()){
  if(!value)return undefined;
  if(/^\d+$/.test(value)){
    const seconds=Number(value);
    return Number.isSafeInteger(seconds)?seconds:undefined;
  }
  const time=Date.parse(value);
  if(!Number.isFinite(time)||new Date(time).toUTCString()!==value)return undefined;
  return Math.max(0,Math.ceil((time-now)/1000));
}
