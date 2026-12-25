/* SPDX-License-Identifier: MIT
 * wpa_supplicant's own tests of SAE against the standard's examples, as a
 * program: they show that the small OpenSSL still has all that WPA3 needs. */
#include "utils/includes.h"
#include "utils/common.h"
#include "utils/module_tests.h"

int main(void)
{
	int failed = common_module_tests() < 0;

	printf("selftest: %s\n", failed ? "FAILED" : "passed");
	return failed;
}
