// Produce a clock result from one instant, including the zone's offset at that instant.
export function datetimeResult(parameters = {}, instant = new Date()) {
  if (!parameters || typeof parameters !== 'object' || Array.isArray(parameters) ||
      Object.keys(parameters).some(key => key !== 'timezone')) {
    throw new Error('Supply datetime parameters with an optional timezone');
  }
  const timezone = parameters.timezone === undefined ? 'UTC' : parameters.timezone;
  if (typeof timezone !== 'string' || !timezone || timezone.startsWith('+') || timezone.startsWith('-')) {
    throw new Error('Supply an IANA timezone name');
  }
  let format;
  try {
    format = new Intl.DateTimeFormat('en-GB', {
      timeZone: timezone, year: 'numeric', month: '2-digit', day: '2-digit',
      hour: '2-digit', minute: '2-digit', second: '2-digit', fractionalSecondDigits: 3,
      hourCycle: 'h23', timeZoneName: 'longOffset'
    });
  } catch (error) {
    if (error instanceof RangeError) throw new Error('Supply an IANA timezone name');
    throw error;
  }
  const p = Object.fromEntries(format.formatToParts(instant).map(part => [part.type, part.value]));
  const offset = p.timeZoneName === 'GMT' ? '+00:00' : p.timeZoneName.slice(3);
  return {datetime: `${p.year}-${p.month}-${p.day}T${p.hour}:${p.minute}:${p.second}.${p.fractionalSecond}${offset}`, timezone};
}
