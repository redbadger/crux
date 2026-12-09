import type { HttpRequest, HttpResult } from "shared_types/crux_http";
import { HttpResponse, HttpHeader, httpResultOk } from "shared_types/crux_http";

export async function request({
  url,
  method,
  headers,
}: HttpRequest): Promise<HttpResult> {
  console.debug(`http ${method} ${url}`);
  const req = new Request(url, {
    method,
    headers: headers.map((header) => [header.name, header.value]),
  });

  const response = await fetch(req);

  const responseHeaders = Array.from(
    response.headers.entries(),
    ([name, value]) => new HttpHeader(name, value),
  );

  const body = await response.arrayBuffer();

  return httpResultOk(
    new HttpResponse(response.status, responseHeaders, new Uint8Array(body)),
  );
}
