// Inventory every registered upstream assertion before applying a Rust filter.
// This avoids running the entire C control suite merely to discover new cases.
#include "gtest/gtest.h"
#include <fstream>
#include <iostream>
#include <string>

static std::string xml(const char* text) {
    std::string result;
    if (!text) return result;
    for (const char* c=text;*c;c++) {
        switch (*c) {
            case '&': result+="&amp;"; break;
            case '<': result+="&lt;"; break;
            case '>': result+="&gt;"; break;
            case '"': result+="&quot;"; break;
            case '\n': result+="&#10;"; break;
            case '\r': result+="&#13;"; break;
            case '\t': result+="&#9;"; break;
            default: result+=*c;
        }
    }
    return result;
}

int main(int argc,char** argv) {
    std::string inventory;
    for (int i=1;i<argc;i++) {
        const std::string arg=argv[i];
        const std::string prefix="--xs_inventory=";
        if (arg.compare(0,prefix.size(),prefix)==0) {
            inventory=arg.substr(prefix.size());
            for (int j=i;j+1<argc;j++) argv[j]=argv[j+1];
            argc--;i--;
        }
    }
    ::testing::InitGoogleTest(&argc,argv);
    if (inventory.empty()) return RUN_ALL_TESTS();
    if (std::ifstream(inventory).good()) {
        std::cerr<<"Inventory already exists: "<<inventory<<"\n";
        return 2;
    }
    std::ofstream out(inventory);
    if (!out) return 3;
    out<<"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n";
    const auto* unit=::testing::UnitTest::GetInstance();
    for (int s=0;s<unit->total_test_suite_count();s++) {
        const auto* suite=unit->GetTestSuite(s);
        for (int i=0;i<suite->total_test_count();i++) {
            const auto* test=suite->GetTestInfo(i);
            out<<"<testcase classname=\""<<xml(suite->name())<<"\" name=\""<<xml(test->name())
                <<"\" file=\""<<xml(test->file())<<"\" line=\""<<test->line()<<"\" status=\"notrun\"";
            if (test->value_param()) out<<" value_param=\""<<xml(test->value_param())<<"\"";
            out<<" />\n";
        }
    }
    out<<"</testsuites>\n";
    return out.good() ? 0:4;
}
