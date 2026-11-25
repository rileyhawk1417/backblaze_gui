---
source: https://www.backblaze.com/apidocs/b2-get-upload-part-url
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### NOTE:

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

------------------------------------------------------------------------

### Returns a URL to use for uploading parts of a large file

When you upload part of a large file to B2, you must call [b2_get_upload_part_url](https://www.backblaze.com/apidocs/b2-get-upload-part-url) first to get the URL for uploading. Then, you use [b2_upload_part](https://www.backblaze.com/apidocs/b2-upload-part) on this URL to upload your data.

An `uploadUrl` and upload `authorizationToken` are valid for 24 hours or until the endpoint rejects an upload, see [b2_upload_file](https://www.backblaze.com/apidocs/b2-upload-file). You can upload as many files to this URL as you need. To achieve faster upload speeds, request multiple uploadUrls and upload your files to these different endpoints in parallel.

------------------------------------------------------------------------

### API Versions

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability.

\n

The `authorizationToken` that must be used when uploading files with this URL. This token is valid for 24 hours or until the `uploadUrl` endpoint rejects an upload, see [b2_upload_part](https://backblaze-prod.us.document360.io/apidocs/b2-upload-part).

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

| status | code                 | description         |
|--------|----------------------|---------------------|
| 403    | storage_cap_exceeded | Usage cap exceeded. |

\n

| status | code                | description                                |
|--------|---------------------|--------------------------------------------|
| 503    | service_unavailable | No uploads available in vault `<vaultId>`. |

\n