---
source: https://www.backblaze.com/apidocs/b2-update-file-legal-hold
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Modifies the [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) legal hold status for an existing file

Used to enable legal hold for a file in an Object Lock-enabled bucket, preventing it from being deleted, or to disable legal hold protections for a file.

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFileLegalHolds` capability.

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

bad_request

\n

\n The request had the wrong fields or illegal values.\n The message returned with the error will describe\n the problem.\n

\n

\n

\n

400

\n

metadata_exceeded

\n

\n This operation is not allowed because of the current file metadata size. If needed, use [b2_copy_file](https://www.backblaze.com/b2/docs/b2_copy_file.html) with `REPLACE metadataDirective` to copy the file using less metadata. Then use [b2_delete_file_version](https://backblaze-prod.us.document360.io/apidocs/b2-delete-file-version) to delete the original version.\n

\n

\n

\n

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |

\n

| status | code | description |
|----|----|----|
| 403 | access_denied | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |
| 403 | cap_exceeded | Usage cap exceeded. |

\n

| status | code | description |
|----|----|----|
| 405 | method_not_allowed | This operation is not allowed because the specified file is a "hide marker." |

\n