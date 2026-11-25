---
source: https://www.backblaze.com/apidocs/b2-delete-key
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### Deletes the application key specified

------------------------------------------------------------------------

### NOTE:

This API endpoint can be called using a `GET` request by converting the parameters in the request body to query parameters.

------------------------------------------------------------------------

### API Versions

#### v4 b2_delete_key (April 24, 2025)

**Please note:** only a [Multi-Bucket Application Key](\u0022https://www.backblaze.com/docs/cloud-storage-native-api-versions#multi-bucket-app-keys\u0022) will work with v4 b2_delete_key. If an earlier API version of b2_delete_key is called using a Multi-Bucket Application Key an error will be returned.

\

For information on all API versions, view our [API changelog.](\u0022https://www.backblaze.com/docs/cloud-storage-native-api-versions\u0022)

</div>

\n

An account authorization token, obtained from [b2_authorize_account](\u0022https://www.backblaze.com/apidocs/b2-authorize-account\u0022). The token must have the `deleteKeys` capability.

\n

The name assigned when the key was created.

\n

A list of strings, each one naming a capability the key has.

\n

The account that this application key is for.

\n

When present, says when this key will expire, in milliseconds since 1970.

\n

When present, restricts access to the buckets in the array.

\n

When present, restricts access to files whose names start with the prefix.

\n

When present and set to s3, the key can be used to sign requests to the [S3 Compatible API](\u0022https://backblaze-prod.us.document360.io/apidocs/introduction-to-the-s3-compatible-api\u0022).

\n

The numeric HTTP status code. Always matches the status in the HTTP response.

\n

A single-identifier code that identifies the error.

\n

A human-readable message, in English, saying what went wrong.

\n

The base URL returned by calling b2_authorize_account

\n