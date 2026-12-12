const columns = ['client','month','request','recorded_at','status','model','input_tokens','cached_tokens','output_tokens','micro_gbp','usd_nano','micro_eur','held_micro_gbp','routing_attempts','app_title','provider_id','fx_date','gbp_per_usd','eur_per_usd','serving_provider'];

function cell(value) {
  if (value == null) return '';
  let text = String(value);
  if (typeof value === 'string' && /^\s*[=+@-]|^[\t\r\n]/.test(text)) text = "'" + text;
  return '"' + text.replaceAll('"','""') + '"';
}

export function statementCsv(client,month,requests) {
  const records=requests.map(row=>({...row,client,month,status:row.status ?? 'settled',held_micro_gbp:row.held_micro_gbp ?? 0}));
  return csvDownload(columns,records,'channel-statement-'+month);
}

export function activityCsv(rows,column,period) {
  const fields=['day','client',...(column?[column]:[]),'requests','input','output','cached','spend','usd_nano','micro_eur'];
  return csvDownload(fields,rows,'channel-activity-'+period);
}

function csvDownload(fields,records,filename) {
  const lines = [fields.join(',')];
  for(const row of records)lines.push(fields.map(name=>cell(row[name])).join(','));
  return new Response(lines.join('\r\n')+'\r\n',{headers:{
    'Content-Type':'text/csv; charset=utf-8','Cache-Control':'no-store',
    'Content-Disposition':'attachment; filename="'+filename+'.csv"'
  }});
}
