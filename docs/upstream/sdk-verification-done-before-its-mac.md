# A done that arrives before the MAC it follows is dropped, and the comparison never ends

During device verification the confirmation messages can arrive in a different order than they were sent. Smaltino carries SDK changes for ordering these messages so both participants can complete verification. The [vendor notes](../../vendor/README.md) track the changes in the SDK and its crypto crate.
