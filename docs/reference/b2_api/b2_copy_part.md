---
source: https://www.backblaze.com/apidocs/b2-copy-part
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Copies part of a file

<div class="section infoBox" style="font-size:1.0625rem;word-break:break-word">

\n

<div class="title">

NOTE:

</div>

\n

<div class="content">

\n

The destination part inherits the encryption selected for the destination large file.

\n

For more information, see [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-server-side-encryption).

\n

</div>

\n

</div>

Copies from an existing B2 file, storing it as a part of a large file which has already been started with [b2_start_large_file](https://www.backblaze.com/apidocs/b2-start-large-file).

When calling [b2_copy_part](https://www.backblaze.com/apidocs/b2-copy-part), by default the entire source file will be copied to the destination. If you wish, you may supply a `range` param to only copy a portion of the source file over.

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability and the `readFiles` capability if the bucket is private.

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | The request had the wrong fields or illegal values. The message returned with the error will describe the problem. |
| 400 | source_too_large | The source file being copied is too large. |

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
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code      | description                      |
|--------|-----------|----------------------------------|
| 404    | not_found | File is not in B2 Cloud Storage. |

\n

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

405

\n

method_not_allowed

\n

method not allowed: \<HTTP METHOD\>

\n

\n

\n

| status | code            | description                                     |
|--------|-----------------|-------------------------------------------------|
| 408    | request_timeout | The service timed out reading the uploaded file |

\n

| status | code | description |
|----|----|----|
| 416 | range_not_satisfiable | The Range header in the request is valid but cannot be satisfied for the file. |

\n