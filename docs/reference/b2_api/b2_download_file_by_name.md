---
source: https://www.backblaze.com/apidocs/b2-download-file-by-name
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### NOTE:

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

------------------------------------------------------------------------

### Downloads one file using a bucket name and file name

The base URL to use comes from the [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) call, and looks something like `https://f345.backblazeb2.com`. The "f" in the URL stands for "file", and the number is the cluster number containing your account. To this\\ base, you add "file/", your bucket name, a "/", and then the name of the file. The file name may itself include more "/" characters.

If you have a bucket named "`photos`", and a file called "`cute/kitten.jpg`", then the URL for downloading that file would be: `https://f345.backblazeb2.com/file/photos/cute/kitten.jpg`.

The response contains the following headers, which contain the same information they did when the file was uploaded:

- Content-Length
- Content-Type
- X-Bz-File-Id
- X-Bz-File-Name
- X-Bz-Content-Sha1
- X-Bz-Info-\* (except for the ones that set other response headers, such as b2-content-disposition)

The response also includes a header with the timestamp from when the upload began:

- X-Bz-Upload-Timestamp

The following headers may be present:

- Content-Disposition : computed from the b2-content-disposition provided when the file was uploaded or specified during the download request.
- Content-Language : computed from the b2-content-language provided when the file was uploaded or specified during the download request.
- Expires : computed from the b2-expires provided when the file was uploaded or specified during the download request.
- Cache-Control : computed from the download request, otherwise the value provided when the file was uploaded, otherwise the value specified on the bucket.
- Content-Encoding : computed from the b2-content-encoding provided when the file was uploaded or specified during the download request.
- X-Bz-Server-Side-Encryption : if the file was encrypted with SSE-B2, then the value is the algorithm used for encryption; otherwise omitted.
- X-Bz-Server-Side-Encryption-Customer-Algorithm : if the file was encrypted with SSE-C, then the value is the algorithm used for encryption; otherwise omitted.
- X-Bz-Server-Side-Encryption-Customer-Key-Md5 : if the file was encrypted with SSE-C, then the value is the MD5 digest of the customer-managed encryption key used for encryption, otherwise omitted.

If the file is in a bucket that is [Object Lock](https://backblaze-prod.us.document360.io/docs/cloud-storage-object-lock)-enabled, then the following headers may also be present:

- X-Bz-File-Retention-Mode : if Object Lock retention settings are enabled for the file and the client has the `readFileRetentions` application key capability, then the value is the file retention mode (`governance` or `compliance`).
- X-Bz-File-Retention-Retain-Until-Timestamp : if Object Lock retention settings are enabled for the file and the client has the `readFileRetentions` application key capability, then the value is the file retention timestamp, specified as a base 10 number of milliseconds since midnight, January 1, 1970 UTC.
- X-Bz-File-Legal-Hold : if Object Lock legal hold has been enabled or disabled for the file and the client has the `readFileLegalHolds` application key capability, then the value is the current status (`on` or `off`).
- X-Bz-Client-Unauthorized-To-Read : if the client does not have `readFileRetentions` and/or `readFileLegalHolds` application key capabilities, then the value will include names of headers which are not present because the client does not have appropriate permissions to access those values (e.g., `X-Bz-File-Retention-Mode,X-Bz-File-Retention-Retain-Until-Timestamp`).

When only the header information is required, use the more efficient `HEAD` request rather than requesting a single byte of the file.

------------------------------------------------------------------------

### API Versions

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `readFiles` capability.

\

This is required if the bucket containing the file is not public. It is optional for buckets that are public.

\

Alternatively, a download authorization token obtained from [b2_get_download_authorization](https://www.backblaze.com/apidocs/b2-get-download-authorization) can be used to access files whose names begin with the filename prefix that was used to generate the download authorization token.

\n

A [byte-range request](https://en.wikipedia.org/wiki/List_of_HTTP_header_fields#range-request-header) that returns part of the stored file.

**NOTE:** Only byte-range requests with a single range of bytes are supported.

The value "bytes=0-99" selects bytes 0 through 99 (inclusive) of the file, so it will return the first 100 bytes. Valid partial byte ranges will cause the response to contain a Content-Range header that specifies which bytes are returned. Invalid byte ranges or a byte range that encloses the entire stored file's content will just return the whole file.

\

Note that the SHA1 checksum returned is still the checksum for the entire file, so it cannot be used on the byte range.

The status code for a successful response to a Range request is `206 Partial Content` when only part of the stored file is returned. The status code for the response is `200 OK` (and no `Content-Range` header is included) when the whole file is returned.

**NOTE:** If your use case requires the `bytes=0-` header to receive a `206 Partial Content` response with the `Content-Range`, please use our [S3-Compatible API](https://www.backblaze.com/apidocs/s3-get-object).

This must be in the request's headers.

\n

An authorization token can be provided in the URL query string instead of being passed in the HTTP header. An account authorization token obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) will allow access to all files in a private bucket. A download authorization token obtained from [b2_get_download_authorization](https://www.backblaze.com/apidocs/b2-get-download-authorization) will allow access to files whose names begin with the filename prefix used to generate the download authorization token. For example:

\

`https://f345.backblazeb2.com/file/photos/cute/kitten.jpg?Authorization=3_20160803004041_53982a92f631a8c7303e3266_d940c7f5ee17cd1de3758aaacf1024188bc0cd0b_000_20160804004041_0006_dnld`

\n if Object Lock retention settings are enabled for the file and the client has the `readFileRetentions` application key capability, then the value is the file retention mode (`governance` or `compliance`). if Object Lock retention settings are enabled for the file and the client has the `readFileRetentions` application key capability, then the value is the file retention timestamp, specified as a base 10 number of milliseconds since midnight, January 1, 1970 UTC. if Object Lock legal hold has been enabled or disabled for the file and the client has the `readFileLegalHolds` application key capability, then the value is the current status (`on` or `off`). If the client does not have `readFileRetentions` and/or `readFileLegalHolds` application key capabilities, then the value will include names of headers which are not present because the client does not have appropriate permissions to access those values (e.g., `X-Bz-File-Retention-Mode`,`X-Bz-File-Retention-Retain-Until-Timestamp`).

\n

\n

\n

status

\n

code

\n

description

\n

\n

\n

\n

\n

400

\n

bad_bucket_id

\n

\n The requested bucket ID does not match an existing bucket.\n

\n

\n

\n

400

\n

bad_request

\n

\n The request had the wrong fields or illegal values.\n The message returned with the error will describe\n the problem.\n

\n

\n

\n

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n

| status | code | description |
|----|----|----|
| 403 | access_denied | The provided customer-managed encryption key is wrong. |
| 403 | download_cap_exceeded | Usage cap exceeded. |
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code      | description                      |
|--------|-----------|----------------------------------|
| 404    | not_found | File is not in B2 Cloud Storage. |

\n

| status | code | description |
|----|----|----|
| 416 | range_not_satisfiable | The Range header in the request is valid but cannot be satisfied for the file. |

\n