// Trusted backend operations only. Call recordTopup after verifying a settled GBP payment.
export function recordTopup(db, payment, agency, creditsPence, paidPence) {
  return db.prepare('INSERT INTO topups(payment,agency,credit_pence,paid_pence) VALUES(?,?,?,?)')
    .bind(payment, agency, creditsPence, paidPence).run();
}

export function reserve(db, request, agency, client, maximumMicroGbp, keyDigest=null) {
  return db.prepare('INSERT INTO reservations(request,agency,client,maximum,key_digest) VALUES(?,?,?,?,?)')
    .bind(request, agency, client, maximumMicroGbp, keyDigest).run();
}

// Settle at zero to release a confirmed unused reservation.
export function settle(db, request, actualMicroGbp) {
  return db.prepare('INSERT INTO settlements(request,actual) VALUES(?,?)')
    .bind(request, actualMicroGbp).run();
}
