---
source: https://www.backblaze.com/apidocs/b2-delete-bucket
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Deletes the bucket specified

Only buckets that contain no version of any files can be deleted.

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

------------------------------------------------------------------------

### API Versions

#### v1: Application keys (July 26, 2018)

Incompatible change: After calling [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) with an application key that does not have the right permissions, this call will return a 401 Unauthorized.

#### v1: Original release (September 22, 2015)

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

\n

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `deleteBuckets` capability.

\n

One of: allPublic, `allPrivate`, `restricted`, `snapshot`, `shared`, or other values added in the future. `allPublic` means that anybody can download the files is the bucket; `allPrivate` means that you need an authorization token to download them; `snapshot` means that it's a private bucket containing snapshots created in the Backblaze web UI.

\n

The Object Lock configuration for this bucket. This field is filtered based on application key capabilities; `readBucketRetentions` capability is required to access the value. See [Object Lock](https://www.backblaze.com/docs/cloud-storage-enable-object-lock-with-the-native-api) for more details on response structure.

\n

The default bucket [Server-Side Encryption](https://backblaze-prod.us.document360.io/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) settings for new files uploaded to this bucket. This field is filtered based on application key capabilities; `readBucketEncryption` capability is required to access the value. See [Server-Side Encryption](https://www.backblaze.com/docs/cloud-storage-enable-server-side-encryption-with-the-native-api) for more details on response structure.

\n

A counter that is updated every time the bucket is modified, and can be used with the `ifRevisionIs` parameter to [b2_update_bucket](https://backblaze-prod.us.document360.io/apidocs/b2-update-bucket) to prevent colliding, simultaneous updates.

\n

| status | code | description |
|----|----|----|
| 400 | bad_bucket_id | The requested bucket ID does not match an existing bucket. |
| 400 | bad_request | \nThe request had the wrong fields or illegal values. The message returned with the error will describe the problem.\n |
| 400 | cannot_delete_non_empty_bucket | A bucket must be empty before it can be deleted. To delete this bucket, first remove all of the files in the bucket, then try the delete operation again. |

\n

| status | code | description |
|----|----|----|
| 401 | bad_auth_token | The auth token used is not valid. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to either get a new one, or an error message describing the problem. |
| 401 | expired_auth_token | The auth token used has expired. Call [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account) again to get a new one. |
| 401 | unauthorized | The auth token used is valid, but does not authorize this call with these parameters. The capabilities of an auth token are determined by the application key used with [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). |

\n