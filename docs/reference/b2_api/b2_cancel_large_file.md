---
source: https://www.backblaze.com/apidocs/b2-cancel-large-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Cancels a file upload

Cancels the upload of a large file, and deletes all of the parts that have been uploaded.

This will return an error if there is no active upload with the given file ID.

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

------------------------------------------------------------------------

### API Versions

#### v1 Application Keys (July 26, 2018)

**Incompatible change** \u2014 After calling [b2_authorize_account](\u0022https://www.backblaze.com/apidocs/b2-authorize-account\u0022) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1 Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](\u0022https://www.backblaze.com/docs/cloud-storage-native-api-versions\u0022)

\n

An account authorization token, obtained from [b2_authorize_account](\u0022https://www.backblaze.com/apidocs/b2-authorize-account\u0022). The token must have the `writeFiles` capability.

\

This is required if the bucket containing the file is not public. It is optional for buckets that are public.

\n

The ID returned by [b2_start_large_file](\u0022https://www.backblaze.com/apidocs/b2-start-large-file\u0022).

\n

The ID of the file whose upload that was canceled.

\n

The unique identifier of the bucket.

\n

The name of the file that was canceled.

\n

The numeric HTTP status code. Always matches the status in the HTTP response.

\n

A single-identifier code that identifies the error.

\n

A human-readable message, in English, saying what went wrong.

\n

The base URL returned by calling b2_authorize_account

\n