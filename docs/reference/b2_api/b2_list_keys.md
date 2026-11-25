---
source: https://www.backblaze.com/apidocs/b2-list-keys
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

### Lists application keys associated with an account

<div>

------------------------------------------------------------------------

### NOTE:

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

------------------------------------------------------------------------

### API Versions

#### v4 b2_list_keys (April 24, 2025)

**Please note:** v4 and v3 of b2_list_keys return different sets of keys.

v4 returns every application key on the account — single-bucket keys, all-buckets keys, and Multi-Bucket Application Keys — regardless of which native API version was used to create the key.

v3 returns only keys scoped to a single bucket or to all buckets. It does not return Multi-Bucket Application Keys.

To retrieve a complete list of an account's keys in a single call, use v4. There is no need to call both v3 and v4.

For information on all API versions, view our [API changelog.](https://www.backblaze.com/docs/cloud-storage-native-api-versions)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `listKeys` capability.

\n

The maximum number of keys to return in the response. Default is 100, maximum is 10000.

NOTE: [b2_list_keys](https://www.backblaze.com/apidocs/b2-list-keys) is a Class C transaction (see [Pricing](https://www.backblaze.com/b2/cloud-storage-pricing.html)). The maximum number of keys returned per transaction is 1000. If you set `maxKeyCount` to more than 1000 and more than 1000 are returned, the call counts as multiple transactions, as if you had made requests in a loop asking for 1000 at a time. For example: if you set `maxKeyCount` to 10000 and 3123 keys are returned, it counts as 4 Class C transactions.

\n

When present and set to `s3`, the key can be used to sign requests to the [S3 Compatible API](https://backblaze-prod.us.document360.io/apidocs/introduction-to-the-s3-compatible-api).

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
| 403 | transaction_cap_exceeded | Transaction cap exceeded. Daily transaction caps apply to non-paying accounts. To view or adjust your caps, [sign in](https://www.backblaze.com/user_signin.htm) to your B2 Cloud Storage account online and select the Caps & Alerts link in the B2 Cloud Storage section of the sidebar. |

\n