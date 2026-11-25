---
source: https://www.backblaze.com/apidocs/b2-list-buckets
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Lists buckets alphabetically by name

When using an authorization token that is restricted to a bucket, you must include the `bucketId` or `bucketName` of that bucket in the request, or the request will be denied.

------------------------------------------------------------------------

### API Versions

#### v2: Remove application key workaround (Sept 13, 2018)

Listing buckets will always return all buckets, unless you ask for just one by specifying `bucketName` or `bucketId`. If you ask for all buckets and your application key is restricted to one bucket, the call is unauthorized.

#### v1: Workaround for existing applications and application keys (August 9, 2018)

When using an application key that is restricted to a bucket, a request to list all buckets will return just that one bucket instead of returning "unauthorized".

#### v1: Application keys (July 26, 2018)

New optional `bucketName` and `bucketId` parameters to [b2_list_buckets](https://backblaze-prod.us.document360.io/apidocs/b2-list-buckets) provide a way to get information about just one bucket. This is useful when using an application key that allows access to only one bucket.

#### v1: Original release (September 22, 2015)

B2 Cloud Storage was released.

\

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `listBuckets` capability.

\n

When `bucketId` is specified, the result will be a list containing just this bucket, if it's present in the account, or no buckets if the account does not have a bucket with this ID.

\n

When `bucketName` is specified, the result will be a list containing just this bucket, if it's present in the account, or no buckets if the account does not have a bucket with this name.

\n

If present, this will be used as a filter for bucket types returned in the list buckets response. If not present, only buckets with bucket types "allPublic", "allPrivate" and "snapshot" will be returned. A special filter value of \["all"\] will return all bucket types.\
\
If present, it must be in the form of a json array of strings containing valid bucket types in quotes and separated by a comma. Valid bucket types include "allPrivate", "allPublic", "restricted", "snapshot", "shared", and other values added in the future.\
\
A bad request error will be returned if "all" is used with other `bucketTypes`, `bucketTypes` is empty, or invalid `bucketTypes` are requested.

\n

The Object Lock configuration for this bucket. This field is filtered based on application key capabilities; `readBucketRetentions` capability is required to access the value. See Object Lock for more details on response structure.

\n

The effective default server-side encryption settings for new files uploaded to this bucket. For callers with `readBucketEncryption`, `value` is SSE-B2 with AES256 even when the bucket has no stored encryption configuration. For callers without that capability, `isClientAuthorizedToRead` is `false` and `value` is `null`. A filtered `null` value does not indicate that encryption is disabled.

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