---
source: https://www.backblaze.com/apidocs/b2-hide-file
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Hides a file so that downloading by name will not find the file

Previous versions of the file are still stored; see [File Versions](https://www.backblaze.com/docs/cloud-storage-file-versions) about what it means to hide a file.

------------------------------------------------------------------------

### API Versions

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability.

\n

The Object Lock retention settings for this file, if any. This field is filtered based on application key capabilities; the `readFileRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Object Lock legal hold status for this file, if any. This field is filtered based on application key capabilities; the `readFileLegalHolds` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure. This field is omitted when the action is "hide" or "folder".

\n

The Replication Status for this file, if any. This will show either `PENDING`, `COMPLETED`, `FAILED`, or `REPLICA` For details see [Cloud Replication](https://backblaze-prod.us.document360.io/docs/cloud-storage-create-a-cloud-replication-rule-with-the-native-api#check-replication-status). This field is omitted when the file is not part of a replication rule.

\n

When the file is encrypted with [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-server-side-encryption#enabling-and-disabling-serverside-encryption), the mode ("SSE-B2" or "SSE-C") and algorithm used to encrypt the data. If the file is not encrypted with Server-Side Encryption, then both mode and algorithm will be `null`. This field is omitted when the action is "hide" or "folder".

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

| status | code      | description                      |
|--------|-----------|----------------------------------|
| 404    | not_found | File is not in B2 Cloud Storage. |

\n