---
source: https://www.backblaze.com/apidocs/b2-finish-large-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Converts the parts that have been uploaded into a single B2 file

After you have uploaded the parts, use this call to combine the uploaded parts into one large file.

It may be that the call to finish a large file succeeds, but you don't know it because the request timed out, or the connection was broken. In that case, retrying will result in a 400 Bad Request response because the file is already finished. If that happens, we recommend calling [b2_get_file_info](https://backblaze-prod.us.document360.io/apidocs/b2-get-file-info) to see if the file is there. If the file is there, you can count the upload as a success.

\n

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

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability.

\n

The Object Lock retention settings for this file, if any. This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status)

\

This field is omitted when the file is not part of a replication rule.

\n

When the file is encrypted with Server-Side Encryption, the mode ("SSE-B2" or "SSE-C") and algorithm used to encrypt the data. If the file is not encrypted with [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-server-side-encryption-with-the-native-api), then both mode and algorithm will be `null`. This field is omitted when the action is "hide" or "folder".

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