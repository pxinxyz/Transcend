# Output projection

After ANSI filtering, ordinary lines append directly to the output. A reusable character buffer handles internal carriage returns by overwriting the line from column zero. The truncation marker and its byte count are included in the budget. When there is insufficient room for a marker and both ends, a UTF-8-safe suffix takes priority. The response signals truncation separately.
