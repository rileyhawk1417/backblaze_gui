---
source: https://www.backblaze.com/apidocs/b2-list-parts
fetched: 2026-11-24
api: "B2 Native API (v4)"
---

<div>

### NOTE:

This API request is now being described as a `GET` request and not a `POST` request, as was the case in previous versions of our documentation.

We made this update because we believe that an API call that retrieves data and does not alter state is more accurately represented as a GET request.

You may still make a POST request to this endpoint by simply submitting a JSON-formatted request body containing the parameters, with `Content-Type` set to `application/json`.

------------------------------------------------------------------------

### Lists the parts that have been uploaded for a large file that has not completed uploading

This call returns at most 1000 entries, but it can be called repeatedly to scan through all of the parts for an upload.

</div>

\n

An account authorization token, obtained from [b2_authorize_account](https://www.backblaze.com/apidocs/b2-authorize-account). The token must have the `writeFiles` capability.

\n

What to pass in to `startPartNumber` for the next search to continue where this one left off, or null if there are no more files. Note this this may not be the number of an actual part, but using it is guaranteed to find the next file in the bucket.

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