---
source: https://www.backblaze.com/apidocs/b2-get-download-authorization
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Generates an authorization token for downloading files

Used to generate an authorization token that can be used to download files with the specified prefix (and other optional headers) from a private B2 bucket. Returns an authorization token that can be passed to b2_download_file_by_name in the Authorization header or as an Authorization parameter.

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

------------------------------------------------------------------------

### API Versions

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `shareFiles` capability.

\n

The file name prefix of files the download authorization token will allow [b2_download_file_by_name](https://www.backblaze.com/apidocs/b2-download-file-by-name) to access. For example, if you have a private bucket named `"photos"` and generate a download authorization token for the fileNamePrefix `"pets/"` you will be able to use the download authorization token to access:

\

`https://f345.backblazeb2.com/file/photos/pets/kitten.jpg` but not `https://f345.backblazeb2.com/file/photos/vacation.jpg`.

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

| status | code | description |
|----|----|----|
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://secure.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n

| status | code                | description |
|--------|---------------------|-------------|
| 503    | service_unavailable | \<various\> |

\n