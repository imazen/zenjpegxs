"""Regression tests for coverage evidence, not codec correctness substitutes."""
import copy
import json
from pathlib import Path
import tempfile
import subprocess
import sys
import unittest
import xml.etree.ElementTree as ET
import importlib.util

from coverage import ACCEPTED, audit, check_control_sources
from source_lock import check, snapshot, ROOT


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory(dir=Path.home() / "tmp")
        self.root = Path(self.scratch.name)
        self.original = ET.Element("testcase", classname="QuantTest",name="corectness_test_c/0",
                                   file="/upstream/tests/UnitTests/TestQuant.cc",value_param="4")
        self.rust = ET.Element("testcase",classname="QuantTest",name="Rust/0",
                              file="/adapter/Quant.cc",value_param="4",status="run")
        props=ET.SubElement(self.rust,"properties")
        for name,value in [("xs_backend","rust"),("xs_rust_calls","9"),("xs_dispatch_permutations","9")]:
            ET.SubElement(props,"property",name=name,value=value)

    def tearDown(self):
        self.scratch.cleanup()

    def xml(self,filename,*cases):
        root=ET.Element("testsuites")
        root.extend(copy.deepcopy(cases))
        path=self.root / filename
        ET.ElementTree(root).write(path)
        return path

    def status(self,rust):
        return audit(self.xml("combined.xml",self.original,rust))[0]["status"]

    def test_execution_receipts_and_parameter_identity(self):
        self.assertEqual(self.status(self.rust),"mapped")
        self.rust.set("value_param","8")
        self.assertEqual(self.status(self.rust),"parameter-mismatch")

    def test_names_alone_are_not_proof(self):
        self.rust.remove(self.rust.find("properties"))
        # A known adapter source is recognized, but lacks an execution receipt.
        self.rust.set("file","/adapter/upstream-tests/Quant.cc")
        self.assertEqual(self.status(self.rust),"rust-missing-backend-receipt")

    def test_failures_skips_and_empty_calls_never_count(self):
        for child,status in [("failure","rust-failed"),("skipped","rust-not-executed")]:
            rust=copy.deepcopy(self.rust)
            ET.SubElement(rust,child)
            self.assertEqual(self.status(rust),status)
        self.rust.find("./properties/property[@name='xs_rust_calls']").set("value","0")
        self.assertEqual(self.status(self.rust),"rust-empty-receipt")

    def test_upstream_rust_named_case_remains_inventory(self):
        self.original.set("name","RustFutureTest")
        result=audit(self.xml("inventory.xml",self.original,self.rust))
        self.assertEqual(len(result),1)
        self.assertEqual(result[0]["status"],"unmapped")

    def test_supplementary_receipts(self):
        baseline=self.xml("baseline.xml",self.original)
        selected=self.xml("selected.xml",self.rust)
        self.assertEqual(audit(baseline,[selected])[0]["status"],"mapped")
        self.rust.set("value_param","other")
        conflicting=self.xml("conflicting.xml",self.rust)
        with self.assertRaisesRegex(ValueError,"Conflicting parameter receipts"):
            audit(baseline,[selected,conflicting])

    def test_corrupt_input_contract_requires_both_grid_and_exact_witness(self):
        self.original.set("file","/upstream/TestUnPack.cc")
        self.original.set("classname","unpack_data_test")
        self.original.set("name","unpack_data_out_of_range_gcli")
        self.original.attrib.pop("value_param")
        self.rust.set("classname","unpack_data_test")
        self.rust.set("name","RustOutOfRangeScalar")
        self.rust.attrib.pop("value_param")
        witness=copy.deepcopy(self.rust);witness.set("name","RustCorruptLaneControl")
        original=self.xml("original.xml",self.original)
        grid=self.xml("grid.xml",self.rust)
        self.assertEqual(audit(original,[grid])[0]["status"],"missing-rust-case")
        proof=self.xml("proof.xml",witness)
        self.assertEqual(audit(original,[grid,proof])[0]["status"],"corruption-contract-missing-proof")
        for name,value in [("corruption_contract","scalar-c"),("scalar_c","65532,65532,65532,65532,"),
                ("vector_c","65532,65533,65533,65533,"),("rust","65532,65532,65532,65532,")]:
            ET.SubElement(witness.find("properties"),"property",name=name,value=value)
        proof=self.xml("proof.xml",witness)
        result=audit(original,[grid,proof])[0]
        self.assertEqual(result["status"],"mapped")
        self.assertIn("vector-C differs",result["contract"])
        witness.find("./properties/property[@name='vector_c']").set("value","other")
        self.assertEqual(audit(original,[grid,self.xml("changed.xml",witness)])[0]["status"],
                         "corruption-contract-missing-proof")

    def test_fixed_frame_binding_requires_exact_parameter_and_child_decode_proof(self):
        self.original.set("file","/upstream/TestDecoderSliceSize.cc")
        self.original.set("classname","FrameAndPacketMode/DecoderSliceSize")
        self.original.set("name","ValidStreamLogsNoSizeWarning/0")
        self.original.set("value_param","'\\\\0'")
        self.rust.set("classname","DecoderSliceSize")
        self.rust.set("name","RustFrameContract")
        self.rust.attrib.pop("value_param")
        self.assertEqual(self.status(self.rust),"parameter-mismatch")
        props=self.rust.find("properties")
        ET.SubElement(props,"property",name="xs_original_parameter",value="'\\\\0'")
        self.assertEqual(self.status(self.rust),"missing-child-decode-proof")
        child=ET.SubElement(props,"property",name="xs_child_rust_decode_frames",value="3")
        self.assertEqual(self.status(self.rust),"missing-child-packet-proof")
        ET.SubElement(props,"property",name="xs_child_packet_decode_calls",value="0")
        ET.SubElement(props,"property",name="xs_child_packet_slice_calls",value="0")
        self.assertEqual(self.status(self.rust),"mapped")
        child.set("value","0")
        self.assertEqual(self.status(self.rust),"missing-child-decode-proof")
        self.original.set("name","ValidStreamLogsNoSizeWarning/1")
        self.assertEqual(self.status(self.rust),"missing-rust-case")
        self.original.set("name","ValidStreamLogsNoSizeWarning/2")
        self.assertEqual(self.status(self.rust),"unmapped")

    def test_register_distinction_requires_actual_writer_and_explicit_scope(self):
        self.original.set("file","/upstream/TestPack.cc")
        self.original.set("classname","pack_group_helper")
        self.original.set("name","load_reversed_and_nibble")
        self.original.attrib.pop("value_param")
        self.rust.set("classname","pack_group_helper")
        self.rust.set("name","RustSignNibble")
        self.rust.attrib.pop("value_param")
        self.assertEqual(self.status(self.rust),"missing-representation-distinction-proof")
        props=self.rust.find("properties")
        for name,value in [("c_only_assertion","C SIMD register lane reversal"),
                ("rust_numeric_assertion","first sign nibble from actual group writer")]:
            ET.SubElement(props,"property",name=name,value=value)
        self.assertEqual(self.status(self.rust),"mapped")
        self.rust.find("./properties/property[@name='xs_rust_calls']").set("value","0")
        self.assertEqual(self.status(self.rust),"rust-empty-receipt")

    def test_packet_transport_requires_scope_and_numeric_execution_receipt(self):
        self.original.set("file","/upstream/TestApiValidation.cc")
        self.original.set("classname","DecoderPacketMode")
        self.original.set("name","CloseWithQueuedSlicesDoesNotHang")
        self.original.attrib.pop("value_param")
        self.rust.set("classname","DecoderPacketMode")
        self.rust.set("name","Rust_CloseWithQueuedSlicesDoesNotHang")
        self.rust.attrib.pop("value_param")
        self.assertEqual(self.status(self.rust),"missing-packet-transport-proof")
        props=self.rust.find("properties")
        scope=ET.SubElement(props,"property",name="xs_packet_transport",value="incremental-slice-reconstruction")
        count=ET.SubElement(props,"property",name="xs_packet_decode_calls",value="200")
        ET.SubElement(props,"property",name="xs_packet_slice_calls",value="600")
        self.assertEqual(self.status(self.rust),"mapped")
        for invalid in ("", "unknown", "-1", "1.5"):
            count.set("value",invalid)
            self.assertEqual(self.status(self.rust),"missing-packet-transport-proof")
        count.set("value","200")
        scope.set("value","whole-frame")
        self.assertEqual(self.status(self.rust),"missing-packet-transport-proof")

    def test_packet_slice_binding_cannot_use_frame_only_receipts(self):
        self.original.set("file","/upstream/TestDecoderSliceSize.cc")
        self.original.set("classname","FrameAndPacketMode/DecoderSliceSize")
        self.original.set("name","ValidStreamLogsNoSizeWarning/1")
        self.original.set("value_param","packet-parameter")
        self.rust.set("classname","DecoderSliceSize")
        self.rust.set("name","RustPacketContract")
        self.rust.attrib.pop("value_param")
        props=self.rust.find("properties")
        ET.SubElement(props,"property",name="xs_original_parameter",value="packet-parameter")
        ET.SubElement(props,"property",name="xs_child_rust_decode_frames",value="3")
        count=ET.SubElement(props,"property",name="xs_child_packet_decode_calls",value="0")
        slices=ET.SubElement(props,"property",name="xs_child_packet_slice_calls",value="0")
        self.assertEqual(self.status(self.rust),"missing-child-packet-proof")
        count.set("value","3")
        self.assertEqual(self.status(self.rust),"missing-child-packet-proof")
        slices.set("value","3")
        self.assertEqual(self.status(self.rust),"mapped")

    def test_c_controls_require_the_exact_original_passing_assertions(self):
        self.original.set("file","/upstream/TestApiValidation.cc")
        self.original.set("classname","EncoderInit")
        self.original.set("name","InvalidApiVersionReturnsError")
        self.original.attrib.pop("value_param")
        original=self.xml("inventory.xml",self.original)
        self.assertEqual(audit(original)[0]["status"],"c-control-not-executed")
        control=copy.deepcopy(self.original);control.set("status","run")
        proof=self.xml("control.xml",control)
        row=audit(original,[proof])[0]
        self.assertEqual(row["status"],"c-control-passed")
        self.assertIn(row["status"],ACCEPTED)
        self.assertNotIn("rust_cases",row)
        self.assertIn("C ABI version",row["distinction"])
        for child,expected in [("failure","c-control-failed"),("skipped","c-control-not-executed")]:
            bad=copy.deepcopy(control);ET.SubElement(bad,child)
            self.assertEqual(audit(original,[self.xml(child+".xml",bad)])[0]["status"],expected)
        control.set("value_param","unreviewed")
        self.assertEqual(audit(original,[self.xml("changed.xml",control)])[0]["status"],"c-control-parameter-mismatch")
        self.original.set("name","FutureVersionCase")
        self.assertEqual(audit(self.xml("future.xml",self.original),[proof])[0]["status"],"unmapped")

    def test_rust_named_receipt_cannot_substitute_for_an_original_c_control(self):
        self.original.set("file","/upstream/TestSample.cc")
        self.original.set("classname","SampleUT")
        self.original.set("name","Sample1")
        self.original.attrib.pop("value_param")
        original=self.xml("inventory.xml",self.original)
        control=copy.deepcopy(self.original);control.set("status","run")
        props=ET.SubElement(control,"properties")
        ET.SubElement(props,"property",name="xs_backend",value="rust")
        self.assertEqual(audit(original,[self.xml("invalid.xml",control)])[0]["status"],"c-control-invalid-backend")

    def test_control_distinctions_are_bound_to_reviewed_source_hashes(self):
        ref=self.root/"reference";tests=ref/"tests/UnitTests";tests.mkdir(parents=True)
        from coverage import CONTROL_MANIFEST
        for name in CONTROL_MANIFEST["source_files_sha256"]:
            (tests/name).write_bytes((ROOT/"reference/SVT-JPEG-XS/tests/UnitTests"/name).read_bytes())
        check_control_sources(ref)
        (tests/"TestSample.cc").write_text("TEST(SampleUT, Sample1) { ASSERT_EQ(actual, 2); }")
        with self.assertRaisesRegex(ValueError,"TestSample.cc"):
            check_control_sources(ref)

    def test_strict_cli_requires_both_rust_and_original_c_execution(self):
        control=ET.Element("testcase",file="/upstream/TestSample.cc",classname="SampleUT",name="Sample1",status="run")
        inventory=self.xml("inventory.xml",self.original,control)
        command=[sys.executable,str(ROOT/"tools/upstream-tests/coverage.py"),str(inventory)]
        proof=self.xml("rust.xml",self.rust)
        result=subprocess.run(command+[str(self.root/"accepted.json"),"--rust-xml",str(proof)],capture_output=True,text=True)
        self.assertEqual(result.returncode,0,result.stdout+result.stderr)
        self.assertEqual(json.loads((self.root/"accepted.json").read_text())["summary"],
                         {"mapped":1,"c-control-passed":1})
        control.set("status","notrun")
        inventory=self.xml("unexecuted.xml",self.original,control)
        result=subprocess.run(command[:2]+[str(inventory),str(self.root/"missing.json"),"--rust-xml",str(proof)],capture_output=True)
        self.assertEqual(result.returncode,1)
        control.set("name","FutureCase");control.set("status","run")
        inventory=self.xml("future.xml",self.original,control)
        result=subprocess.run(command[:2]+[str(inventory),str(self.root/"future.json"),"--rust-xml",str(proof)],capture_output=True)
        self.assertEqual(result.returncode,1)

    def test_parity_runner_adds_c_controls_to_positive_filter(self):
        spec=importlib.util.spec_from_file_location("upstream_runner",ROOT/"tools/run-upstream-tests.py")
        runner=importlib.util.module_from_spec(spec);spec.loader.exec_module(runner)
        controls=[("TestSample.cc","SampleUT.Sample1")]
        self.assertEqual(runner.parity_filter("*Rust*",controls),"*Rust*:SampleUT.Sample1")
        self.assertEqual(runner.parity_filter("*Rust*-*Repeated*",controls),
                         "*Rust*:SampleUT.Sample1-*Repeated*")

    def test_upstream_workflow_matrix_changes_require_review(self):
        ref=self.root/"reference";tests=ref/"tests";tests.mkdir(parents=True)
        (tests/"TestExample.cc").write_text("ASSERT_EQ(actual,1);")
        workflows=ref/".github/workflows";workflows.mkdir(parents=True)
        matrix=workflows/"tests.yaml";matrix.write_text("matrix: {threads: [1, 4]}\n")
        lock=self.root/"lock.json"
        lock.write_text(json.dumps(snapshot(ref,(ROOT/"reference/upstream-revision.txt").read_text().strip())))
        check(ref,lock)
        matrix.write_text("matrix: {threads: [1, 8]}\n")
        with self.assertRaisesRegex(ValueError,"tests.yaml"):
            check(ref,lock)

    def test_complete_reference_guard_rejects_changes_missing_and_extra_sources(self):
        spec=importlib.util.spec_from_file_location("reference_verifier",ROOT/"tools/verify-reference.py")
        verifier=importlib.util.module_from_spec(spec);spec.loader.exec_module(verifier)
        ref=self.root/"reference";ref.mkdir();source=ref/"test.c";source.write_bytes(b"")
        expected={"test.c":"e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"}
        self.assertEqual(verifier.verify(ref,expected),[])
        source.write_text("int changed;")
        self.assertEqual(verifier.verify(ref,expected),["mismatch: test.c"])
        source.unlink();(ref/"extra.c").write_text("int extra;")
        self.assertEqual(set(verifier.verify(ref,expected)),{"missing: test.c","unexpected: extra.c"})

    def test_offline_reference_lock_must_match_the_active_pin(self):
        lock=self.root/"wrong-reference.json"
        lock.write_text(json.dumps({"revision":"0"*40,"blob_sha1":{"test.c":"unused"}}))
        result=subprocess.run([sys.executable,str(ROOT/"tools/verify-reference.py"),"--tree-json",str(lock)],
                              capture_output=True,text=True)
        self.assertNotEqual(result.returncode,0)
        self.assertIn("revision differs",result.stderr)

    def test_staged_reference_verification_never_changes_active_pin(self):
        ref=self.root/"candidate";ref.mkdir();(ref/"test.c").write_bytes(b"")
        pin=ROOT/"reference/upstream-revision.txt";original=pin.read_bytes();revision="a"*40
        tree=self.root/"candidate-tree.json"
        tree.write_text(json.dumps({"revision":revision,"blob_sha1":
                                   {"test.c":"e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"}}))
        output=self.root/"proposed-tree.json"
        command=[sys.executable,str(ROOT/"tools/verify-reference.py"),"--reference",str(ref),
                 "--revision",revision,"--tree-json",str(tree),"--write-lock-candidate",str(output)]
        result=subprocess.run(command,capture_output=True,text=True)
        self.assertEqual(result.returncode,0,result.stdout+result.stderr)
        self.assertEqual(json.loads(output.read_text())["revision"],revision)
        self.assertEqual(pin.read_bytes(),original)
        self.assertNotEqual(subprocess.run(command,capture_output=True).returncode,0)

    def test_changed_existing_golden_requires_review(self):
        ref=self.root / "reference"
        tests=ref / "tests"
        tests.mkdir(parents=True)
        source=tests / "TestExample.cc"
        source.write_text("ASSERT_EQ(actual,1);")
        lock=self.root / "lock.json"
        lock.write_text(json.dumps(snapshot(ref,(ROOT / "reference/upstream-revision.txt").read_text().strip())))
        check(ref,lock)
        source.write_text("ASSERT_EQ(actual,2);")
        with self.assertRaisesRegex(ValueError,"TestExample.cc"):
            check(ref,lock)

    def test_staged_candidate_does_not_relabel_the_active_revision(self):
        pin=ROOT / "reference/upstream-revision.txt"
        active=pin.read_bytes()
        ref=self.root/"candidate";tests=ref/"tests";tests.mkdir(parents=True)
        (tests/"TestNew.cc").write_text("ASSERT_EQ(actual,7);")
        proposed=self.root/"proposed.json";revision="a"*40
        command=[sys.executable,str(ROOT/"tools/upstream-tests/source_lock.py"),str(ref),
                 "--write-candidate",str(proposed),"--revision",revision]
        subprocess.run(command,check=True,capture_output=True)
        self.assertEqual(json.loads(proposed.read_text())["revision"],revision)
        self.assertEqual(pin.read_bytes(),active)
        self.assertNotEqual(subprocess.run(command,capture_output=True).returncode,0)
        self.assertNotEqual(subprocess.run(command[:-2]+["--revision","invalid"],capture_output=True).returncode,0)

    def test_both_colour_transform_directions_are_required(self):
        self.original.set("file","/upstream/TestMctEnc.cc")
        self.original.set("classname","MctEnc")
        self.original.set("name","ForwardRctIsExactInverseOfDecoderInverseRct/0")
        self.rust.set("classname","MctEnc")
        self.rust.set("name","RustForward/0")
        original=self.xml("original.xml",self.original)
        forward=self.xml("forward.xml",self.rust)
        self.assertEqual(audit(original,[forward])[0]["status"],"missing-rust-case")
        self.rust.set("name","RustInverse/0")
        inverse=self.xml("inverse.xml",self.rust)
        self.assertEqual(audit(original,[forward,inverse])[0]["status"],"mapped")


if __name__ == "__main__":
    unittest.main()
